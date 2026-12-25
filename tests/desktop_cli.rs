use serde_json::{json, Value};
use std::{
    fs, io::Write, path::Path, process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

fn workspace(db: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_akshaya-search"));
    cmd.arg("workspace").arg(db);
    cmd
}

fn send(db: &Path, request: Value) -> Output {
    let mut child = workspace(db).arg("desktop").stdin(Stdio::piped())
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&serde_json::to_vec(&request).unwrap()).unwrap();
    child.wait_with_output().unwrap()
}

fn ok(db: &Path, request: Value) -> Value {
    let out = send(db, request);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn local_desktop_roundtrip() {
    let dir = std::env::temp_dir().join(format!("ak-desk-{}-{}", std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let db = dir.join("personal.sqlite");
    for section in ["note", "task", "document", "draft"] {
        let mut item = json!({"section":section,"title":"Working copy","body":"வணக்கம்\nSearchable\n"});
        if section == "draft" {
            item["from"] = json!("editor@example.org");
            item["to"] = json!("test@example.org");
        }
        let created = ok(&db, json!({"op":"save","item":item}));
        assert_eq!(created["revision"], 1);
        let page = ok(&db, json!({"op":"list","section":section,"query":"வண Search"}));
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert!(page["items"][0].get("body").is_none());
        let id = &page["items"][0]["id"];
        let mut edited = ok(&db, json!({"op":"open","section":section,"id":id}));
        assert_eq!(edited, created);
        edited["body"] = json!("Another paragraph");
        if section == "task" { edited["done"] = json!(true); }
        let saved = ok(&db, json!({"op":"save","item":edited}));
        assert_eq!(saved["revision"], 2);
        assert_eq!(saved["done"], section == "task");
        assert!(!send(&db, json!({"op":"save","item":created})).status.success());
        let empty = ok(&db, json!({"op":"list","section":section,"query":"Searchable"}));
        assert_eq!(empty["items"], json!([]));
        if section == "document" {
            assert!(workspace(&db).args(["office","delete",id.as_str().unwrap(),"2"])
                .output().unwrap().status.success());
        }
    }
    for invalid in [
        json!({"op":"list","section":"inbox"}), json!({"op":"send","section":"draft"}),
        json!({"op":"list","section":"note","offset":10001}),
        json!({"op":"list","section":"note","query":" ".repeat(513)}),
        json!({"op":"save","item":{"section":"note","title":"Test","body":"x".repeat(16385)}}),
    ] {
        assert!(!send(&db, invalid).status.success());
    }
    assert!(workspace(&db).arg("check").output().unwrap().status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_office_search_calculation_and_exports() {
    let dir = std::env::temp_dir().join(format!("ak-native-office-{}-{}", std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let db = dir.join("personal.sqlite");
    let cells = json!([["Widgets","12","=B1*3"],["","5","=SUM(B1:B2)"]]);
    let calc = ok(&db, json!({"op":"calculate","cells":cells}));
    assert_eq!(calc["values"][0][2], "36");
    assert_eq!(calc["values"][1][2], "17");
    assert_eq!(ok(&db,json!({"op":"list","section":"sheet"}))["items"],json!([]));
    let slides = json!([{"title":"Launch","bullets":["திட்டம்","<script>"]}]);
    for (section, content, query, format, expected) in [
        ("sheet",json!({"kind":"spreadsheet","cells":cells}),"Widg","csv","\"17\""),
        ("deck",json!({"kind":"presentation","slides":slides}),"திட்டம்","html","&lt;script&gt;"),
    ] {
        let created = ok(&db, json!({"op":"save","item":{
            "section":section,"title":"Example","content":content
        }}));
        let id = &created["id"];
        assert_eq!(created["content"], content);
        let hits = ok(&db, json!({"op":"list","section":section,"query":query}));
        assert_eq!(hits["items"][0]["id"], *id);
        let opened = ok(&db,json!({"op":"open","section":section,"id":id}));
        assert_eq!(opened,created);
        assert!(!send(&db,json!({"op":"open","section":"document","id":id})).status.success());
        let export = json!({"op":"export","section":section,"id":id,"format":format,"revision":1});
        let reply = ok(&db, export.clone());
        let output = Path::new(reply["path"].as_str().unwrap());
        assert_eq!(output.parent().unwrap().file_name().unwrap(), "Exports");
        assert!(fs::read_to_string(output).unwrap().contains(expected));
        assert!(!send(&db,export.clone()).status.success());
        fs::remove_file(output).unwrap();
        let mut changed = opened.clone();
        changed["title"] = json!("Updated");
        assert_eq!(ok(&db,json!({"op":"save","item":changed}))["revision"],2);
        assert!(!send(&db,export).status.success());
        assert!(!send(&db,json!({"op":"save","item":opened})).status.success());
    }
    for bad in [
        json!({"op":"calculate","cells":[["x".repeat(257)]]}),
        json!({"op":"save","item":{"section":"deck","title":"A","content":{"kind":"spreadsheet","cells":[["1"]]}}}),
        json!({"op":"save","item":{"section":"sheet","title":"A","content":{"kind":"spreadsheet","cells":[["a\nb"]]}}}),
        json!({"op":"export","section":"sheet","id":"../outside","format":"csv","revision":1}),
    ] {
        assert!(!send(&db,bad).status.success());
    }
    assert!(workspace(&db).arg("check").output().unwrap().status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reading_list_survives_restarts_and_rejects_stale_writes() {
    let dir = std::env::temp_dir().join(format!("ak-reading-{}-{}",std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let db = dir.join("personal.sqlite");
    let reader = |request:Value| json!({"op":"reading","request":request});
    let save = reader(json!({"action":"save","source":"https://example.org/post?id=123#key",
        "title":"Rust notes","body":"Memory safety and borrowing."}));
    let first = ok(&db,save.clone());
    assert_eq!(first["source"],"https://example.org/post");
    assert_eq!(first["duplicate"],false);
    let id = &first["id"];
    let mark = reader(json!({"action":"mark","id":id,"revision":1,"starred":true,"finished":true}));
    let marked = ok(&db,mark.clone());
    assert_eq!(marked["revision"],2);
    assert!(!send(&db,mark).status.success());
    let duplicate = ok(&db,save);
    assert_eq!(duplicate["id"],*id);
    assert_eq!(duplicate["duplicate"],true);
    assert_eq!(duplicate["starred"],true);
    let list = |filter| ok(&db,reader(json!({"action":"list","query":"borrow*","filter":filter})));
    assert_eq!(list("unread")["items"],json!([]));
    assert_eq!(list("starred")["items"][0]["id"],*id);
    let open = reader(json!({"action":"open","id":id}));
    assert_eq!(ok(&db,open.clone())["body"],first["body"]);
    let remove = |revision| reader(json!({"action":"remove","id":id,"revision":revision}));
    assert!(!send(&db,remove(1)).status.success());
    ok(&db,remove(2));
    assert!(!send(&db,open).status.success());
    assert_eq!(list("all")["items"],json!([]));
    assert!(workspace(&db).arg("check").output().unwrap().status.success());
    fs::remove_dir_all(dir).unwrap();
}
