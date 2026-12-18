use crate::sandbox::Sandbox;
use std::time::Instant;

fn timed<T>(name: &str, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = run();
    println!("{name}: {:?}", start.elapsed());
    value
}

/// Run with `--nocapture` to see the durations.
#[test]
fn a_repository_with_2000_changed_files() {
    let sandbox = Sandbox::new();
    let work = sandbox.empty_repo("work");
    let body: String = (0..60).map(|line| format!("    let value_{line} = compute({line});\n")).collect();
    let path = |n: usize| format!("src/module_{}/file_{n}.rs", n % 40);
    for n in 0..2000 {
        work.write(&path(n), format!("fn f{n}() {{\n{body}}}\n"));
    }
    work.commit("all");
    for n in 0..2000 {
        work.write(&path(n), format!("fn f{n}() {{\n{}}}\n", body.replace("value_30", "other")));
    }
    for n in 0..500 {
        work.write(&format!("new/file_{n}.rs"), format!("fn n{n}() {{}}\n"));
    }

    let diff = timed("working diff", || work.repo.working_diff(None, None).unwrap());
    assert_eq!(diff.len(), 2500);
    assert!(diff.iter().all(|file| file.added == 1 && !file.cut));
    let one = timed("diff of one file", || work.repo.working_diff(None, Some(&[path(0)])).unwrap());
    assert_eq!(one.len(), 1);
    assert_eq!(timed("status", || work.repo.status().unwrap()).dirty, 2500);
    assert_eq!(timed("list of the files", || work.repo.list_files(None).unwrap()).len(), 2500);
    assert_eq!(timed("tree", || work.repo.tree("src").unwrap()).len(), 40);
    let points = work.repo.checkpoints("refs/checkpoints");
    assert_eq!(timed("save of a checkpoint", || points.save("cp_1").unwrap()).files, 2500);
    work.run(&["checkout", "--quiet", "--", "."]);
    assert_eq!(timed("preview", || points.preview("cp_1").unwrap()).files.len(), 2000);
    assert_eq!(timed("restore", || points.restore("cp_1").unwrap()).len(), 2000);
    assert!(points.preview("cp_1").unwrap().files.is_empty());
    work.commit("changed");
    work.write("a.txt", "one change\n");
    assert_eq!(timed("save of one changed file", || points.save("cp_2").unwrap()).files, 1);
    assert_eq!(timed("diff of one changed file", || points.changes_since("cp_1", None).unwrap()).len(), 1);
    assert_eq!(timed("range diff", || work.repo.range_diff("HEAD~1", "HEAD").unwrap()).len(), 2500);
    timed("discovery", || sandbox.git.discover(&[sandbox.path("")]));
}
