//! End-to-end smoke across the actual binary, persisted workspace, and exports.
use std::{fs,path::Path,process::{Command,Output},time::{SystemTime,UNIX_EPOCH}};
fn run(db:&Path,args:&[&str])->Output{
    Command::new(env!("CARGO_BIN_EXE_akshaya-search")).arg("workspace").arg(db).args(args).output().unwrap()
}
fn ok(db:&Path,args:&[&str])->String{
    let out=run(db,args);
    assert!(out.status.success(),"{args:?}: {}",String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn office_and_mail_cli() {
    let dir=std::env::temp_dir().join(format!("akshaya-office-mail-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let db=dir.join("personal.sqlite");
    let demo=Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let file=|name:&str|demo.join(name).to_string_lossy().into_owned();
    let path=|name:&str|dir.join(name).to_string_lossy().into_owned();
    ok(&db,&["office","put",&file("office-document.json")]);
    ok(&db,&["office","put",&file("office-sheet.json")]);
    ok(&db,&["office","put",&file("office-slides.json")]);
    assert!(ok(&db,&["office","list","all"]).contains("demo-slides"));
    ok(&db,&["office","export","demo-report","html",&path("doc.html")]);
    ok(&db,&["office","export","demo-budget","csv",&path("budget.csv")]);
    ok(&db,&["office","export","demo-slides","html",&path("slides.html")]);
    assert!(fs::read_to_string(dir.join("budget.csv")).unwrap().contains("\"32\""));
    assert!(fs::read_to_string(dir.join("slides.html")).unwrap().contains("Local-first platform"));
    assert!(!run(&db,&["office","export","demo-report","html",&path("doc.html")]).status.success());
    ok(&db,&["mail","put",&file("mail-draft.json")]);
    ok(&db,&["mail","import","imported",&file("mail-inbox.eml")]);
    assert!(ok(&db,&["mail","search","illustrative"]).contains("imported"));
    ok(&db,&["mail","export","demo-draft",&path("draft.eml")]);
    assert!(fs::read_to_string(dir.join("draft.eml")).unwrap().contains("Content-Type: text/plain"));
    ok(&db,&["mail","move","imported","trash","1"]);
    assert!(!run(&db,&["mail","delete","imported","1"]).status.success());
    ok(&db,&["mail","delete","imported","2"]);
    assert!(ok(&db,&["check"]).contains("passed"));
    fs::remove_dir_all(dir).unwrap();
}
