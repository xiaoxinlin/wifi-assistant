//! The platform's file dialogs. Each call shows the dialog and waits for it;
//! on Android the Kotlin layer will hand over picks instead.

/// Lets the user pick one or more files to offer. Empty when the dialog is
/// closed without a pick.
pub fn pick_files() -> Result<Vec<String>, String> {
    crate::pick::files(&[])
}

/// Lets the user pick one picture. `None` when the dialog is closed.
pub fn pick_image() -> Result<Option<String>, String> {
    crate::pick::file(&[("图片", "*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp")])
}

/// Lets the user pick a folder. `None` when the dialog is closed.
pub fn pick_folder() -> Result<Option<String>, String> {
    crate::pick::folder()
}
