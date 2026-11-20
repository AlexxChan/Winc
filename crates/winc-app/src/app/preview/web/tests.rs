use super::*;

#[test]
fn browser_links_recognize_url_files_and_localhost() {
    assert_eq!(
        link_url("[InternetShortcut]\r\nURL=https://example.com/?a=1\r\n"),
        Some("https://example.com/?a=1")
    );
    assert_eq!(
        link_url("\u{feff}http://localhost:5173/\n"),
        Some("http://localhost:5173/")
    );
    assert!(is_link(Path::new("Docs.URL")));
}

#[test]
fn browser_links_reject_non_web_and_credential_urls() {
    for url in [
        "file:///tmp/index.html",
        "https:///path",
        "javascript:alert(1)",
        "https://user:password@example.com/",
        "https://example.com/\nhttps://other.com",
    ] {
        assert!(link_url(url).is_none(), "{url}");
    }
}
