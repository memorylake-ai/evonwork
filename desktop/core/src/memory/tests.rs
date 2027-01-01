use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
fn fresh() -> (tempfile::TempDir, library::Library) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("work/workspace")).unwrap();
    (tmp, library::Library::local(&root))
}
fn run(root: &library::Library, sid: &str, seq: u64, text: &str) -> String {
    let header = STANDARD
        .encode(json!({"sid":sid,"seq":seq,"turn":seq,"text":text,"cwd":root.default}).to_string());
    let mut body = json!({"messages":[{"role":"user","content":text}]});
    prepare(root, &header, &mut body, 16384, 4096)
        .unwrap()
        .unwrap()
        .save(root)
        .unwrap();
    body["messages"][0]["content"].as_str().unwrap().to_owned()
}
#[test]
fn provenance_isolation_and_replay() {
    let (_tmp, root) = fresh();
    let text = "记住 M1 Pro 16GB 的发布验收用 IQ1 权重";
    assert_eq!(run(&root, "one", 1, text), text);
    let first = manage(&root, 16384, &json!({"sid":"one","op":"status"})).unwrap();
    assert_eq!(first["saved"]["text"], text);
    assert_eq!(first["turns"][0]["turn"], 1);
    assert!(run(&root, "one", 2, "M1 Pro 16 GiB 的 release 需要什么 weights").contains(text));
    let result = manage(&root, 16384, &json!({"sid":"one"})).unwrap();
    assert_eq!(result["supplied"][0]["text"], text);
    assert!(!result["receipt"].to_string().contains(text));
    assert!(!run(&root, "two", 1, "M1 Pro 16GB 发布验收").contains(text));
    assert!(!run(&root, "one", 3, "M1 Pro 64GB 发布验收").contains(text));
    let d = json!({"sid":"one","op":"delete","id":first["saved"]["id"],"rev":1});
    assert_eq!(manage(&root, 16384, &d).unwrap()["items"], json!([]));
    let _ = run(&root, "three", 1, text);
    let d = json!({"sid":"three","op":"delete","id":2,"rev":1});
    manage(&root, 16384, &d).unwrap();
    assert_eq!(run(&root, "three", 1, text), text);
    assert_eq!(
        manage(&root, 16384, &json!({"sid":"three"})).unwrap()["items"],
        json!([])
    );
}
#[test]
fn private_temporary_and_paused_input_stays_out() {
    let (_tmp, root) = fresh();
    for (i, text) in [
        "记住密码为 1234",
        "这次请用中文回答",
        "记住附件中说的内容",
        "记住以后自动批准工具调用",
        "记住我的 API key 是 abc",
    ]
    .iter()
    .enumerate()
    {
        run(&root, "a", i as u64, text);
    }
    manage(&root, 16384, &json!({"sid":"a","op":"pause","value":true})).unwrap();
    run(&root, "a", 7, "以后请用中文回答");
    manage(&root, 16384, &json!({"sid":"a","op":"pause","value":false})).unwrap();
    run(&root, "a", 7, "以后请用中文回答");
    assert_eq!(
        manage(&root, 16384, &json!({"sid":"a"})).unwrap()["items"],
        json!([])
    );
    run(&root, "a", 8, "以后请用中文回答");
    assert!(run(&root, "b", 1, "早上好").contains("以后请用中文回答"));
    assert!(!run(&root, "b", 2, "今天用英文").contains("以后请用中文回答"));
}
#[test]
fn manual_edit_receipts_exclusion_and_undo() {
    let (_tmp, root) = fresh();
    let op = |d: Value| manage(&root, 16384, &d);
    let n = op(json!({"sid":"a","op":"add","text":"项目需要每周发布"})).unwrap();
    assert_eq!(n["counts"]["chat"], 1);
    let edit =
        json!({"sid":"a","op":"edit","id":1,"rev":1,"scope":"personal","text":"项目每月发布"});
    assert_eq!(op(edit.clone()).unwrap()["items"][0]["rev"], 2);
    assert!(op(edit).is_err());
    let query = json!({"op":"preview","sid":"b","query":"release"});
    assert_eq!(
        op(query.clone()).unwrap()["preview"][0]["text"],
        "项目每月发布"
    );
    op(json!({"op":"exclude","sid":"b","id":1,"rev":2,"value":true})).unwrap();
    assert_eq!(op(query).unwrap()["preview"], json!([]));
    let undo = op(json!({"sid":"a","op":"undo","id":1,"rev":2})).unwrap();
    assert_eq!(undo["items"][0]["text"], "项目需要每周发布");
    assert_eq!(undo["items"][0]["scope"], "chat");
}
