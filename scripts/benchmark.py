"""Windows measurement for Lumiv's documented samples. Requires pywin32 and numpy.

Run on an interactive desktop with the default window size:
    python scripts/benchmark.py path/to/lumiv.exe target/benchmark

Save these files under the sample root, one file per subdirectory:
    gallery/gallery.jpg
        https://www.gstatic.com/webp/gallery/1.jpg
    bunny/bunny.mp4
        https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/1080/Big_Buck_Bunny_1080_10s_5MB.mp4
    Fronalpstock_big/Fronalpstock_big.jpg
        https://upload.wikimedia.org/wikipedia/commons/3/3f/Fronalpstock_big.jpg

Round zero warms the cache. Both timings start at process launch. Content
detection uses a contrast threshold tuned for these samples. Working set
and peak working set are sampled about two seconds after detection.
"""
import argparse
from hashlib import sha256
import ctypes
from pathlib import Path
from statistics import median
import subprocess
import time

import numpy as np
import win32api
import win32gui as gui
import win32process as proc
import win32ui

user = ctypes.windll.user32
user.PrintWindow.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint]
clock = time.perf_counter
SAMPLES = {
    "gallery.jpg": "ddbdb9cdb5f109c567d2aafd076288cd57187e7a97d94898c72591dbfe28235c",
    "bunny.mp4": "e131ad42621442758a3acb899bfbdfeeab0b40c7e2f7c7e66683f58a09a99aee",
    "Fronalpstock_big.jpg": "24eb29eccdf0af691b406d1a3d22c0ef5d761cc454d8a917848c33958f6fc857",
}


def window(pid):
    h = 0
    while True:
        h = gui.FindWindowEx(0, h, "Lumiv.Picture.Movie", None)
        if not h or proc.GetWindowThreadProcessId(h)[1] == pid:
            return h


def frame(h):
    _, _, width, height = gui.GetClientRect(h)
    dc = gui.GetDC(h)
    src = win32ui.CreateDCFromHandle(dc)
    dest = src.CreateCompatibleDC()
    bmp = win32ui.CreateBitmap()
    bmp.CreateCompatibleBitmap(src, width, height)
    old = dest.SelectObject(bmp)
    try:
        if not user.PrintWindow(h, dest.GetSafeHdc(), 3):
            raise RuntimeError("PrintWindow failed")
        pixels = np.frombuffer(bmp.GetBitmapBits(True), dtype=np.uint8).reshape(height, width, 4)
        # Sample the middle of the client area, excluding playback controls.
        return pixels[height//4:height*3//4:6, width//4:width*3//4:6, :3].astype(np.int16)
    finally:
        dest.SelectObject(old)
        gui.DeleteObject(bmp.GetHandle())
        dest.DeleteDC()
        src.DeleteDC()
        gui.ReleaseDC(h, dc)


def measure(exe, media):
    si = subprocess.STARTUPINFO()
    si.dwFlags = subprocess.STARTF_USESHOWWINDOW
    si.wShowWindow = 4  # SW_SHOWNOACTIVATE
    start = clock()
    app = subprocess.Popen([exe] + ([media] if media else []), startupinfo=si)
    h = None
    try:
        while clock() - start < 8:
            if app.poll() is not None:
                raise RuntimeError(f"Exited early: {app.returncode}")
            h = window(app.pid)
            if h and gui.IsWindowVisible(h):
                break
            time.sleep(.003)
        else:
            raise RuntimeError("Window not found")
        visible = clock()
        while clock() - start < 8:
            sample = frame(h)
            now = clock()
            if sample.max(axis=2).std() > 24:
                break
            time.sleep(.005)
        else:
            raise RuntimeError("No high-contrast frame detected")
        time.sleep(.45)
        a = frame(h)
        time.sleep(max(0, now + 2 - clock()))
        handle = win32api.OpenProcess(0x0410, False, app.pid)
        try:
            mem = proc.GetProcessMemoryInfo(handle)
        finally:
            handle.Close()
        b = frame(h)
        if media and media.suffix == ".mp4":
            if np.abs(a - b).mean() < 3:
                raise RuntimeError("Video did not advance")
        elif np.abs(sample - b).mean() > 3:
            raise RuntimeError("Detected a transient frame, check the window")
        return ((visible - start) * 1000, (now - start) * 1000,
                mem["WorkingSetSize"] / 2**20, mem["PeakWorkingSetSize"] / 2**20)
    finally:
        if h and gui.IsWindow(h) and proc.GetWindowThreadProcessId(h)[1] == app.pid:
            gui.PostMessage(h, 0x10, 0, 0)
        try:
            app.wait(2)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("exe", type=Path)
    parser.add_argument("samples", type=Path, help="Sample root with the layout shown above")
    parser.add_argument("--runs", type=int, default=9)
    args = parser.parse_args()
    if args.runs < 1 or not args.exe.is_file():
        parser.error("Supply a valid executable and a positive run count")
    user.SetProcessDpiAwarenessContext(-4)
    cases = {"home": None}
    for name, digest in SAMPLES.items():
        media = args.samples / Path(name).stem / name
        if sha256(media.read_bytes()).hexdigest() != digest:
            parser.error(f"Unexpected sample: {name}")
        if set(media.parent.iterdir()) != {media}:
            parser.error(f"Keep only {name} in its directory to avoid preloading")
        cases[name] = media.resolve()

    results = {key: [] for key in cases}
    print("round,case,visible_ms,content_ms,working_set_MiB,peak_MiB")
    for i in range(args.runs + 1):
        for key, media in cases.items():
            values = measure(args.exe.resolve(), media)
            print(i, key, *(round(v, 2) for v in values), sep=",", flush=True)
            if i:
                results[key].append(values)
    for key, rows in results.items():
        print("median", key, *(round(median(col), 2) for col in zip(*rows)), sep=",")


if __name__ == "__main__":
    main()
