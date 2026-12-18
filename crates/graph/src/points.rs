use crate::changes::Change;
use crate::deps::{self, Manifest};
use crate::part::{Part, part};
use crate::path::{extension, file_name, parent};
use crate::risk::{Fact, risk};
use crate::source::Source;
use crate::sql::Statement;
use protocol::{DiffSide, Point, PointKind};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

/// The dependencies that no manifest of the repository asked for before.
pub fn new_dependencies(
    changes: &[Change],
    before: (&dyn Source, &[String]),
    after: (&dyn Source, &[String]),
) -> Vec<Point> {
    let changed: Vec<(&Change, Manifest)> = changes
        .iter()
        .filter(|change| !matches!(part(&change.diff.path), Part::Skipped | Part::Test) && change.after.is_some())
        .filter_map(|change| Some((change, deps::manifest(&change.diff.path)?)))
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }
    let known = read_manifests(before, |manifest, path, text| {
        manifest.dependencies(path, text).into_iter().map(|one| one.name).collect()
    });
    let own = read_manifests(after, |manifest, _, text| manifest.own_name(text).into_iter().collect());
    let is_in = |list: &[(Manifest, Vec<String>)], manifest: Manifest, name: &String| {
        list.iter().any(|(other, names)| other.is_same_language(manifest) && names.contains(name))
    };

    let mut seen = HashSet::new();
    let mut points = Vec::new();
    for (change, manifest) in changed {
        let text = change.after.as_ref().map_or("", |read| &read.text);
        for one in manifest.dependencies(&change.diff.path, text) {
            if is_in(&known, manifest, &one.name) || is_in(&own, manifest, &one.name) || !seen.insert(one.name.clone())
            {
                continue;
            }
            points.push(Point {
                kind: PointKind::NewDependency { name: one.name.clone() },
                subject: one.name,
                anchor: Some(change.anchor(DiffSide::New, one.line)),
                risk: risk(Fact::Dependency { development: one.development }),
                message: None,
            });
        }
    }
    points
}

fn read_manifests(
    (source, files): (&dyn Source, &[String]),
    read: impl Fn(Manifest, &str, &str) -> Vec<String>,
) -> Vec<(Manifest, Vec<String>)> {
    files
        .iter()
        .filter(|path| !matches!(part(path), Part::Skipped | Part::Test))
        .filter_map(|path| {
            let manifest = deps::manifest(path)?;
            Some((manifest, read(manifest, path, &source.read(path)?)))
        })
        .collect()
}

/// One point for each schema statement that the pull request adds, changes or removes.
pub fn schema_changes(changes: &[Change]) -> Vec<Point> {
    let is_code = |change: &&Change| matches!(change.part, Part::Source(_) | Part::Sql);
    let statements = |side: DiffSide| -> Vec<(&Change, &Statement)> {
        let code = changes.iter().filter(is_code).filter_map(|change| Some((change, change.side(side)?)));
        code.flat_map(|(change, read)| read.outline.statements.iter().map(move |one| (change, one))).collect()
    };
    let before = statements(DiffSide::Old);
    let after = statements(DiffSide::New);
    let old_bodies: HashSet<&str> = before.iter().map(|(_, one)| one.body.as_str()).collect();
    let new_subjects: HashSet<&str> = after.iter().map(|(_, one)| one.subject.as_str()).collect();

    let mut seen = HashSet::new();
    let mut points = Vec::new();
    let mut add = |change: &Change, subject: &str, side: DiffSide, line: u32, destructive: bool| {
        if seen.insert((side, subject.to_string())) {
            points.push(Point {
                kind: PointKind::Schema,
                subject: subject.into(),
                anchor: Some(change.anchor(side, line)),
                risk: risk(Fact::Schema { destructive }),
                message: None,
            });
        }
    };
    for (change, one) in after.iter().filter(|(_, one)| !old_bodies.contains(one.body.as_str())) {
        add(change, &one.subject, DiffSide::New, one.line, one.destructive);
    }
    for (change, one) in before.iter().filter(|(_, one)| !new_subjects.contains(one.subject.as_str())) {
        add(change, &one.subject, DiffSide::Old, one.line, false);
    }
    for change in changes.iter().filter(|change| is_migration(&change.diff.path)) {
        let has_sql =
            [&change.before, &change.after].into_iter().flatten().any(|read| !read.outline.statements.is_empty());
        if !has_sql {
            let side = if change.after.is_some() { DiffSide::New } else { DiffSide::Old };
            let Some(read) = change.side(side) else { continue };
            add(change, &change.diff.path, side, first_changed_line(change, side), deletes_data(&read.text));
        }
    }
    points
}

/// A migration can describe the schema in code, without SQL.
fn is_migration(path: &str) -> bool {
    const FOLDERS: &[&str] = &["migrations", "migration", "migrate"];
    let name = file_name(path);
    let is_code = !matches!(part(path), Part::Skipped | Part::Test | Part::Doc | Part::Other);
    let folder = parent(path);
    extension(path) == "prisma"
        || (is_code
            && name != "__init__.py"
            && (folder.split('/').any(|folder| FOLDERS.contains(&folder)) || folder.ends_with("alembic/versions")))
}

static DELETES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"drop_column|drop_table|dropColumn|dropTable|renameColumn|rename_column|alter_column|RemoveField|RenameField|DeleteModel|AlterField",
    )
    .ok()
});
static WAY_BACK: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"def downgrade|def down\b|exports\.down|function down|\bdown\s*[(=:]").ok());

fn deletes_data(text: &str) -> bool {
    let end = WAY_BACK.as_ref().and_then(|back| back.find(text)).map_or(text.len(), |found| found.start());
    DELETES.as_ref().is_some_and(|deletes| deletes.is_match(&text[..end]))
}

fn first_changed_line(change: &Change, side: DiffSide) -> u32 {
    let mut lines = change.diff.hunks.iter().flat_map(|hunk| &hunk.lines);
    let found = match side {
        DiffSide::New => lines.find(|line| line.old.is_none()).and_then(|line| line.new),
        DiffSide::Old => lines.find(|line| line.new.is_none()).and_then(|line| line.old),
    };
    found.unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_migrations() {
        assert!(is_migration("db/migrations/0002_add_body.py"));
        assert!(is_migration("alembic/versions/ab12.py"));
        assert!(is_migration("prisma/schema.prisma"));
        assert!(!is_migration("db/migrations/__init__.py"));
        assert!(!is_migration("db/migrations/README.md"));
        assert!(!is_migration("src/versions/a.py"));
    }

    #[test]
    fn the_way_back_of_a_migration_does_not_count() {
        assert!(!deletes_data("def upgrade():\n    op.add_column()\ndef downgrade():\n    op.drop_column()\n"));
        assert!(deletes_data("def upgrade():\n    op.drop_column()\ndef downgrade():\n    op.add_column()\n"));
        assert!(deletes_data("migrations.RemoveField('page', 'body')"));
    }
}
