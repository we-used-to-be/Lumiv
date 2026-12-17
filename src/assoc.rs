// Explicit opt-in only. Do not write per-extension defaults or UserChoice.
use crate::model::*;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

const CLASSES: &str = "Software\\Classes";
const REGISTERED: &str = "Software\\RegisteredApplications";
const CAPABILITIES: &str = "Software\\LumivViewer\\Capabilities";
const NAME: &str = "LumivViewer";
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
unsafe fn make(path: &str) -> Result<Key> {
    let mut key = HKEY::default();
    RegCreateKeyW(HKEY_CURRENT_USER, &HSTRING::from(path), &mut key).ok()?;
    Ok(Key(key))
}
unsafe fn set(path: &str, name: &str, value: &str) -> Result<()> {
    let key = make(path)?;
    let data: Vec<u8> = value
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    RegSetValueExW(key.0, &HSTRING::from(name), 0, REG_SZ, Some(&data)).ok()
}
unsafe fn open_with(ext: &str, id: &str) -> Result<()> {
    let key = make(&format!("{CLASSES}\\{ext}\\OpenWithProgids"))?;
    RegSetValueExW(key.0, &HSTRING::from(id), 0, REG_NONE, None).ok()
}
fn missing_ok(code: WIN32_ERROR) -> Result<()> {
    if code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND {
        Ok(())
    } else {
        code.ok()
    }
}
unsafe fn remove_value(path: &str, name: &str) -> Result<()> {
    let mut key = HKEY::default();
    let status = RegOpenKeyExW(
        HKEY_CURRENT_USER,
        &HSTRING::from(path),
        0,
        KEY_SET_VALUE,
        &mut key,
    );
    if status != ERROR_SUCCESS {
        return missing_ok(status);
    }
    let key = Key(key);
    missing_ok(RegDeleteValueW(key.0, &HSTRING::from(name)))
}
unsafe fn register() -> Result<()> {
    let exe = std::env::current_exe().map_err(|_| Error::from(E_FAIL))?;
    let exe = exe
        .to_str()
        .filter(|e| !e.contains('"'))
        .ok_or_else(|| Error::from(E_INVALIDARG))?;
    for (id, label, exts, ico) in [
        (PHOTO_PROGID, "Lumiv 图片", PHOTO_EXTS, PHOTO_ICON),
        (MOVIE_PROGID, "Lumiv 视频", MOVIE_EXTS, MOVIE_ICON),
    ] {
        let base = format!("{CLASSES}\\{id}");
        set(&base, "", label)?;
        set(
            &format!("{base}\\DefaultIcon"),
            "",
            &document_icon(exe, ico),
        )?;
        set(
            &format!("{base}\\shell\\open\\command"),
            "",
            &open_command(exe),
        )?;
        for ext in exts {
            open_with(ext, id)?;
            set(&format!("{CAPABILITIES}\\FileAssociations"), ext, id)?;
        }
    }
    set(CAPABILITIES, "ApplicationName", "Lumiv")?;
    set(
        CAPABILITIES,
        "ApplicationDescription",
        "Lumiv 本地图片与视频查看器",
    )?;
    set(REGISTERED, NAME, CAPABILITIES)?;
    Ok(())
}
unsafe fn unregister() -> Result<()> {
    let mut result = remove_value(REGISTERED, NAME);
    // Remove only our specifically named values in the shared file-type keys.
    for (id, extensions) in [(PHOTO_PROGID, PHOTO_EXTS), (MOVIE_PROGID, MOVIE_EXTS)] {
        for ext in extensions {
            if let Err(e) = remove_value(&format!("{CLASSES}\\{ext}\\OpenWithProgids"), id) {
                result = Err(e);
            }
        }
        if let Err(e) = missing_ok(RegDeleteTreeW(
            HKEY_CURRENT_USER,
            &HSTRING::from(format!("{CLASSES}\\{id}")),
        )) {
            result = Err(e);
        }
    }
    if let Err(e) = missing_ok(RegDeleteTreeW(
        HKEY_CURRENT_USER,
        &HSTRING::from(CAPABILITIES),
    )) {
        result = Err(e);
    }
    result
}
pub unsafe fn handle_cli() -> bool {
    let mut args = std::env::args_os().skip(1);
    let Some(first) = args.next() else {
        return false;
    };
    let remove = first == "--unregister-open-with";
    if (!remove && first != "--register-open-with") || args.next().is_some() {
        return false;
    }
    if !remove {
        let h = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
        let have_icons = h.is_some_and(|h| {
            [PHOTO_ICON, MOVIE_ICON]
                .iter()
                .all(|&id| LoadIconW(h, PCWSTR(id as usize as *const u16)).is_ok())
        });
        if !have_icons {
            let _=MessageBoxW(None,w!("此构建不含文件图标资源，未登记。请使用完整便携包，或用 Windows SDK 资源编译器重新构建。"),w!("Lumiv"),MB_OK|MB_ICONWARNING);
            return true;
        }
    }
    let text = if remove {
        w!("移除 Lumiv 的打开方式登记？如果曾把 Lumiv 设为默认程序，请在 Windows 设置中重新选择。不会删除媒体文件。")
    } else {
        w!("将 Lumiv 加入当前用户的「打开方式」和「默认应用」候选？不会更改现有默认程序。请选择一个不会移动的 Lumiv.exe 位置。")
    };
    if MessageBoxW(
        None,
        text,
        w!("Lumiv · 打开方式"),
        MB_OKCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) != IDOK
    {
        return true;
    }
    let result = if remove { unregister() } else { register() };
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    match result {
        Ok(()) if !remove => {
            let _=MessageBoxW(None,w!("已登记 Lumiv，默认程序没有更改。若想使用新的文件图标，请在 Windows「设置 → 应用 → 默认应用」按扩展名选用 Lumiv。"),w!("Lumiv"),MB_OK|MB_ICONINFORMATION);
        }
        Ok(()) => {
            let _ = MessageBoxW(
                None,
                w!("已移除 Lumiv 的打开方式登记。"),
                w!("Lumiv"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        Err(e) => {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(format!(
                    "操作未全部完成（{:08X}）。可重新运行登记，或用移除脚本清理 Lumiv 的登记项。",
                    e.code().0
                )),
                w!("Lumiv"),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
    true
}
