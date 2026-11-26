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

#[test]
fn terminated_content_process_retries_only_once_per_document_revision() {
    let key = (DocumentId(5), 3);
    let mut browser = Browser {
        loaded: Some(key),
        ..Browser::default()
    };
    browser.process_terminated();
    assert_eq!(browser.loaded, None);
    assert_eq!(browser.recovery_key, Some(key));
    assert!(!browser.failed);

    // 重建后再次退出，保留失败状态供用户手动刷新，不循环重试。
    browser.loaded = Some(key);
    browser.process_terminated();
    assert_eq!(browser.loaded, Some(key));
    assert!(browser.failed);

    browser.loaded = Some((DocumentId(5), 4));
    browser.process_terminated();
    assert!(browser.loaded.is_none());
    assert!(!browser.failed);
}
