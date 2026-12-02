use rustyshare::ui::win32_dragdrop::self_test_drop_source_qi;

#[test]
fn ole_drop_source_query_interface_rejects_unsupported_interfaces() {
    self_test_drop_source_qi().expect("ComDropSource QueryInterface contract should hold");
}