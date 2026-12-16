; Generated from PHOTO_EXTS and MOVIE_EXTS in src/model.rs.

!macro PhotoExtensions operation progid
  !insertmacro ${operation} ".jpg" "${progid}"
  !insertmacro ${operation} ".jpeg" "${progid}"
  !insertmacro ${operation} ".png" "${progid}"
  !insertmacro ${operation} ".bmp" "${progid}"
  !insertmacro ${operation} ".gif" "${progid}"
  !insertmacro ${operation} ".webp" "${progid}"
  !insertmacro ${operation} ".tif" "${progid}"
  !insertmacro ${operation} ".tiff" "${progid}"
!macroend

!macro MovieExtensions operation progid
  !insertmacro ${operation} ".mp4" "${progid}"
  !insertmacro ${operation} ".m4v" "${progid}"
  !insertmacro ${operation} ".mov" "${progid}"
  !insertmacro ${operation} ".mkv" "${progid}"
  !insertmacro ${operation} ".avi" "${progid}"
  !insertmacro ${operation} ".wmv" "${progid}"
  !insertmacro ${operation} ".webm" "${progid}"
  !insertmacro ${operation} ".mpg" "${progid}"
  !insertmacro ${operation} ".mpeg" "${progid}"
!macroend

