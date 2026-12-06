//! Placeholder for platforms without a file dialog in the core (Android,
//! where the Kotlin layer hands over picked files instead). Every call
//! answers "nothing picked".

/// `Ok(None)` reads as "cancelled".
pub fn file(_filter: &[(&str, &str)]) -> Result<Option<String>, String> {
    Ok(None)
}

pub fn files(_filter: &[(&str, &str)]) -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

pub fn folder() -> Result<Option<String>, String> {
    Ok(None)
}
