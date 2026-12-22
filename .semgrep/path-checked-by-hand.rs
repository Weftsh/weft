fn local(next: Option<&str>) -> String {
    match next {
        // The sign-in's own check, as it was: a tab after the first slash went through it.
        // ruleid: path-checked-by-hand
        Some(path) if path.starts_with('/') && !path.starts_with("//") && !path.contains('\\') => path.to_owned(),
        _ => "/".to_owned(),
    }
}

fn back(query: &Query) -> String {
    // ruleid: path-checked-by-hand
    let path = query.path.as_deref().filter(|p| p.starts_with('/') && !p.starts_with("//")).unwrap_or("/");
    // ok: path-checked-by-hand
    let path = LocalPath::parse(path).unwrap_or_else(LocalPath::root);
    // ok: path-checked-by-hand
    if query.url.starts_with("//") {
        return String::new();
    }
    path.to_string()
}
