//! Command dispatch.
//!
//! See covmap/theory/main.tex §5 for the model. Output is line-oriented
//! and pipe-friendly.

mod content;
mod inspect;

use crate::cache::{self, HydrateOutcome};
use crate::connection::{Connection, Link};
use crate::covering::{self, Covering, CoveringEntry};
use crate::iterator::{
    self, ConnectionOrder, Iter, IterSource, Order, Snapshot, Task, TaskBody, TaskState,
};
use crate::peer;
use crate::repo::Repo;
use crate::segment::{self, Segment, HASH_LEN};
use crate::walk::{self, DEFAULT_LABEL};
use content::{ContentFormat, ContentRange, SourceContext};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub fn dispatch(args: Vec<String>) -> io::Result<u8> {
    if args.len() < 2 {
        print_usage();
        return Ok(2);
    }
    let cmd = args[1].as_str();
    let rest: Vec<String> = args[2..].to_vec();

    // Top-level --version / -V.
    if matches!(cmd, "--version" | "-V") {
        println!("covmap {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }

    if let Some(command) = command(cmd) {
        if rest.iter().any(|arg| arg == "-h" || arg == "--help") {
            print_command_help(command);
            return Ok(0);
        }
        return (command.run)(&rest);
    }

    match cmd {
        "help" | "-h" | "--help" => match rest.first() {
            Some(name) => match command(name) {
                Some(command) => {
                    print_command_help(command);
                    Ok(0)
                }
                None => {
                    eprintln!("unknown command: {name}");
                    print_usage();
                    Ok(2)
                }
            },
            None => {
                print_usage();
                Ok(0)
            }
        },
        _ => {
            eprintln!("unknown command: {cmd}");
            print_usage();
            Ok(2)
        }
    }
}

type CommandHandler = fn(&[String]) -> io::Result<u8>;

/// One authoritative top-level command registry drives both dispatch and help.
struct CommandSpec {
    name: &'static str,
    usage: &'static str,
    summary: &'static str,
    detail: &'static str,
    run: CommandHandler,
    plumbing: bool,
}

#[rustfmt::skip]
const COMMANDS: &[CommandSpec] = &[
    CommandSpec { name: "init", usage: "", summary: "create .covmap/ in the cwd", detail: "", run: cmd_init, plumbing: false },
    CommandSpec { name: "cover", usage: "[<covering>]", summary: "add selected missing files", detail: "", run: cmd_cover, plumbing: false },
    CommandSpec { name: "rm", usage: "covering <C> | connection <K> | link <K> <A> <B> | iterator <I> | peer <alias>", summary: "delete exactly one identified entity", detail: "", run: cmd_rm, plumbing: false },
    CommandSpec { name: "hydrate", usage: "[<covering>]", summary: "reconstruct missing live objects", detail: "", run: cmd_hydrate, plumbing: false },
    CommandSpec { name: "status", usage: "[<covering>]", summary: "report files, segments, drift, and connection participation/integrity", detail: "", run: inspect::cmd_status, plumbing: false },
    CommandSpec { name: "show", usage: "<addr> [--content|--content-plain|--no-content] [--all]", summary: "inspect a segment, covering, region, link, or connection", detail: "  focused segments, file/range regions, and links include numbered content by default\n  --no-content selects compact metadata/relationships; --all is connection-summary only", run: inspect::cmd_show, plumbing: false },
    CommandSpec { name: "ls", usage: "[-l] [<covering>] [<region> ...] [--label <l>] [--linked|--unlinked]", summary: "list segments, optionally narrowed to regions", detail: "", run: inspect::cmd_ls, plumbing: false },
    CommandSpec { name: "grep", usage: "[-l] [-c <C>] <pattern>", summary: "list segments whose label or content matches", detail: "", run: inspect::cmd_grep, plumbing: false },
    CommandSpec { name: "diff", usage: "<C1> <C2>", summary: "list added, removed, and shared segments", detail: "", run: inspect::cmd_diff, plumbing: false },
    CommandSpec { name: "label", usage: "<C>:<addr> <label>", summary: "relabel the addressed segment", detail: "", run: cmd_label, plumbing: false },
    CommandSpec { name: "name", usage: "<C>:<h|@name> <name|->", summary: "set, rename, or clear (-) a segment name", detail: "", run: cmd_name, plumbing: false },
    CommandSpec { name: "annotate", usage: "<C>:<addr> [-m <msg>]... | -", summary: "set, replace, clear (-), or print a segment message", detail: "", run: cmd_annotate, plumbing: false },
    CommandSpec { name: "split", usage: "<C>:<segment|file> <cut> [<cut> ...]", summary: "atomically insert line[:column] cuts; apply metadata separately", detail: "", run: cmd_split, plumbing: false },
    CommandSpec { name: "merge", usage: "<C>:<addr1> <C>:<addr2> [<label>]", summary: "merge two adjacent segments", detail: "", run: cmd_merge, plumbing: false },
    CommandSpec { name: "recut", usage: "<C>:<addr> | recut --remap [<C>[:<addr>]] [--threshold <f>]", summary: "refresh one segment or diff-remap a covering onto edited files", detail: "", run: cmd_recut, plumbing: false },
    CommandSpec { name: "link", usage: "<K> <A> <B> [-m <msg>]...", summary: "add a link to a connection", detail: "  <A> and <B>: @name, hash prefix, or file:line[:col] in that side's covering\n  repeated messages form blank-line-separated paragraphs\n  on re-link, -m '' clears the note and no message flag preserves it", run: cmd_link, plumbing: false },
    CommandSpec { name: "connect", usage: "<C_A> [<peer>:]<C_B> [<K>]", summary: "create an empty connection", detail: "  omit <peer>: for a same-repository target", run: cmd_connect, plumbing: false },
    CommandSpec { name: "peer", usage: "bind <alias> <path> | ls | rename <old> <new>", summary: "manage checkout-local peer bindings", detail: "", run: cmd_peer, plumbing: false },
    CommandSpec { name: "prune", usage: "<K>", summary: "drop links whose endpoints are no longer in their coverings", detail: "", run: cmd_prune, plumbing: false },
    CommandSpec { name: "iter", usage: "[<name> <verb> ...]", summary: "manage ordered, resumable worklists", detail: "  <name> new <C> [--order file|label] [--label <l>]\n  <name> new connection <K> [--order source|target]\n  <name> next/current [--content|--content-plain|--no-content]\n  <name> done/skip [-m <msg>]...\n  <name> choose <addr> | choose <source> <target>\n  <name> rewind [<addr>] | rewind [<source> <target>]\n  <name> peek [--all] [--content|--content-plain|--no-content] | status | finished\n  bare iter lists all iterators; remove with: covmap rm iterator <I>", run: cmd_iter, plumbing: false },
    CommandSpec { name: "html", usage: "[-o <path>] [--covering <C> | --connection <K>]", summary: "render a static HTML browser", detail: "  --covering renders a standalone covering; --connection renders its source and target\n  --covering and --connection are mutually exclusive\n  with neither selector, one connection is auto-selected if only one exists\n  no connections: default covering; multiple connections: choose a selector", run: cmd_html, plumbing: false },
    CommandSpec { name: "migrate", usage: "[--recover-covering <legacy>]...", summary: "upgrade .covmap/ format 1/2/3/4 to 5", detail: "", run: crate::migrate::run, plumbing: false },
    CommandSpec { name: "hash-segment", usage: "<file> <a[:col]> <b[:col]> [-w]", summary: "", detail: "", run: cmd_hash_segment, plumbing: true },
    CommandSpec { name: "cat-segment", usage: "<hash>", summary: "", detail: "", run: cmd_cat_segment, plumbing: true },
    CommandSpec { name: "ls-segments", usage: "<covering>", summary: "", detail: "", run: cmd_ls_segments, plumbing: true },
    CommandSpec { name: "ls-links", usage: "<connection>", summary: "", detail: "", run: cmd_ls_links, plumbing: true },
    CommandSpec { name: "rev-parse", usage: "<addr>", summary: "", detail: "", run: cmd_rev_parse, plumbing: true },
    CommandSpec { name: "fsck", usage: "[--broken-links] [--offline [--hydrate]]", summary: "", detail: "", run: cmd_fsck, plumbing: true },
];

impl CommandSpec {
    fn invocation(&self) -> String {
        match self.usage {
            "" => self.name.to_string(),
            usage => format!("{} {usage}", self.name),
        }
    }
}

fn command(name: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|command| command.name == name)
}

fn print_command_help(command: &CommandSpec) {
    println!("covmap {}", command.invocation());
    if !command.summary.is_empty() {
        println!("  {}", command.summary);
    }
    if !command.detail.is_empty() {
        println!("{}", command.detail);
    }
}

fn print_commands(plumbing: bool) {
    for command in COMMANDS
        .iter()
        .filter(|command| command.plumbing == plumbing)
    {
        let invocation = command.invocation();
        if command.summary.is_empty() {
            eprintln!("  {invocation}");
        } else if invocation.len() < 40 {
            eprintln!("  {invocation:<40} {}", command.summary);
        } else {
            eprintln!("  {invocation}\n      {}", command.summary);
        }
    }
}

fn print_usage() {
    eprintln!(
        "covmap {} — coverings and connections between repositories\n\nPORCELAIN",
        env!("CARGO_PKG_VERSION")
    );
    print_commands(false);
    eprintln!("\nRun `covmap <command> --help` for one synopsis.\n\nPLUMBING");
    print_commands(true);
}

// ---- helpers --------------------------------------------------------------

fn current_repo() -> io::Result<Repo> {
    Repo::discover(&env::current_dir()?)
}

fn resolve_covering(repo: &Repo, name: &str) -> io::Result<Covering> {
    let n = if name == "HEAD" {
        repo.read_head()?
    } else {
        name.to_string()
    };
    Covering::read(repo, &n)
}

/// Address forms for `show` / `rev-parse`:
///   <hash>            -> segment via objects/
///   <C>:<h>           -> segment whose hash starts with <h> in covering <C>
fn parse_addr(s: &str) -> (Option<String>, String) {
    if let Some((c, h)) = s.split_once(':') {
        (Some(c.to_string()), h.to_string())
    } else {
        (None, s.to_string())
    }
}

/// Parse a `<line>` or `<line>:<col>` argument (both 1-indexed). A bare
/// line number yields `col = None` (the first character of the line).
fn parse_line_col(s: &str) -> io::Result<(usize, Option<usize>)> {
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "<line> must be a positive integer, optionally <line>:<col>",
        )
    };
    match s.split_once(':') {
        Some((l, c)) => {
            let line: usize = l.parse().map_err(|_| bad())?;
            let col: usize = c.parse().map_err(|_| bad())?;
            if line == 0 || col == 0 {
                return Err(bad());
            }
            Ok((line, Some(col)))
        }
        None => {
            let line: usize = s.parse().map_err(|_| bad())?;
            if line == 0 {
                return Err(bad());
            }
            Ok((line, None))
        }
    }
}

fn short(h: &str) -> &str {
    let n = h.len().min(HASH_LEN);
    &h[..n]
}

// ---- init -----------------------------------------------------------------

fn cmd_init(args: &[String]) -> io::Result<u8> {
    if !args.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("init: unexpected arg '{}'", args[0]),
        ));
    }
    let cwd = env::current_dir()?;
    let _ = Repo::init(&cwd)?;
    println!("Initialized covmap in {}", cwd.join(".covmap").display());
    println!("  HEAD -> main (run `covmap cover` to populate)");
    println!(
        "  Project artifacts: selection policy, .covmap/coverings, \
         .covmap/connections, and covmap metadata"
    );
    println!("  Local state:       .covmap/objects, .covmap/iterators, .covmap/local");
    println!("  Next:              git add .covmap");
    Ok(0)
}

// ---- cover ----------------------------------------------------------------

/// `cover` is *additive and idempotent*: it walks the repo, and for
/// every selected readable UTF-8 file that the covering doesn't already
/// cover, it adds a single whole-file `unknown` segment. Existing segments
/// are never touched.
fn cmd_cover(args: &[String]) -> io::Result<u8> {
    let mut name_override: Option<String> = None;
    for a in args {
        if a.starts_with('-') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("cover: unexpected flag '{a}'"),
            ));
        }
        if name_override.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cover accepts a single covering name",
            ));
        }
        name_override = Some(a.clone());
    }
    let repo = current_repo()?;
    let name = match name_override {
        Some(n) if n == "HEAD" => repo.read_head()?,
        Some(n) => {
            crate::repo::validate_covering_name(&n)?;
            n
        }
        None => repo.read_head()?,
    };
    let mut cov = match Covering::read(&repo, &name) {
        Ok(c) => c,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Covering {
            name: name.clone(),
            entries: Vec::new(),
        },
        Err(error) => return Err(error),
    };
    let policy = walk::SelectionPolicy::load(&repo, &name)?;
    let selection = policy.select(&repo.root)?;
    for pattern in &selection.unmatched_include {
        let source = pattern
            .file
            .strip_prefix(&repo.root)
            .unwrap_or(&pattern.file);
        eprintln!(
            "warning: {}:{}: include pattern '{}' matches no discoverable file",
            source.display(),
            pattern.line,
            pattern.text
        );
    }
    let already = cov.covered_files();
    for file in &already {
        if !policy.admitted(file) {
            eprintln!(
                "warning: covering '{name}' keeps '{file}', which current selection policy does not admit"
            );
        }
    }
    let mut added = 0usize;
    let mut skipped_binary = 0usize;
    for rel in selection.files {
        let rel_str = walk::rel_string(&rel);
        if already.contains(&rel_str) {
            continue;
        }
        let abs = repo.root.join(&rel);
        let lines = match walk::read_text_lines(&abs)? {
            Some(l) => l,
            None => {
                skipped_binary += 1;
                eprintln!("(skipping non-UTF-8 file: {rel_str})");
                continue;
            }
        };
        if lines.is_empty() {
            continue;
        }
        let seg = walk::whole_file_segment(&rel_str, &lines);
        segment::write_object(&repo.objects_dir(), &seg)?;
        cov.entries.push(CoveringEntry {
            hash: seg.hash(),
            file: seg.file,
            a: seg.a,
            a_col: None,
            b: seg.b,
            b_col: None,
            label: seg.label,
            name: None,
            message: None,
        });
        added += 1;
    }
    cov.entries
        .sort_by(|a, b| a.file.cmp(&b.file).then(a.a.cmp(&b.a)));
    cov.write(&repo)?;
    let st = covering::stats(&cov);
    println!(
        "Covering '{}': {} segments, {} lines ({} added{})",
        cov.name,
        st.cardinality,
        st.total_lines,
        added,
        if skipped_binary > 0 {
            format!(", {skipped_binary} binary file(s) skipped")
        } else {
            String::new()
        }
    );
    Ok(0)
}

// ---- remove covering ------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoveringConnectionSide {
    Source,
    Target,
    Both,
}

impl CoveringConnectionSide {
    fn description(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
            Self::Both => "source and target",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CoveringConnectionDependency {
    name: String,
    side: CoveringConnectionSide,
}

#[derive(Clone, Debug)]
struct CoveringRemoval {
    covering: Covering,
    was_head: bool,
    had_selection_policy: bool,
    iterator_warnings: Vec<String>,
}

fn connection_inventory_error(
    repo: &Repo,
    covering: &str,
    connection: Option<&str>,
    error: io::Error,
) -> io::Error {
    let subject = match connection {
        Some(name) => format!(
            "connection '{}' at {}",
            name,
            repo.connections_dir().join(name).display()
        ),
        None => format!("connection directory {}", repo.connections_dir().display()),
    };
    io::Error::new(
        error.kind(),
        format!(
            "cannot remove covering '{covering}': cannot inspect {subject}: {error}\n\
             removal is blocked for every covering because unreadable connection state may hide \
             a dependency\n\
             restore a valid tracked copy, or inspect and back up the corrupt state before \
             repairing or explicitly removing it; `covmap rm connection` also refuses malformed refs"
        ),
    )
}

/// Connections are live referential dependencies, so discovery is
/// fail-closed: every local ref must parse before a covering can be removed.
fn discover_covering_connection_dependencies(
    repo: &Repo,
    name: &str,
) -> io::Result<Vec<CoveringConnectionDependency>> {
    let directory = repo.connections_dir();
    // Keep this explicit check: Connection::list treats a non-directory as
    // empty, while fail-closed removal must reject an incomplete inventory.
    match fs::metadata(&directory) {
        Ok(metadata) if !metadata.is_dir() => {
            return Err(connection_inventory_error(
                repo,
                name,
                None,
                io::Error::new(io::ErrorKind::InvalidData, "not a directory"),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(connection_inventory_error(repo, name, None, error)),
    }
    let connection_names = Connection::list(repo)
        .map_err(|error| connection_inventory_error(repo, name, None, error))?;
    let mut dependencies = Vec::new();
    for connection_name in connection_names {
        let connection = Connection::read(repo, &connection_name).map_err(|error| {
            connection_inventory_error(repo, name, Some(&connection_name), error)
        })?;
        let source = connection.source_covering == name;
        let target = connection.target_peer == peer::SELF && connection.target_covering == name;
        let side = match (source, target) {
            (true, true) => Some(CoveringConnectionSide::Both),
            (true, false) => Some(CoveringConnectionSide::Source),
            (false, true) => Some(CoveringConnectionSide::Target),
            (false, false) => None,
        };
        if let Some(side) = side {
            dependencies.push(CoveringConnectionDependency {
                name: connection.name,
                side,
            });
        }
    }
    Ok(dependencies)
}

fn advisory_iterator_warning(detail: String) -> String {
    format!("{detail}; removal proceeded because iterator state is advisory")
}

/// Iterators are retained snapshots, not live referential dependencies.
/// Discovery is therefore fail-open: readable matching origins and any
/// inventory failures become warnings, never deletion blockers.
fn discover_covering_iterator_warnings(repo: &Repo, name: &str) -> Vec<String> {
    let directory = repo.iterators_dir();
    // Keep this explicit check: Iter::list treats a non-directory as empty,
    // while fail-open removal must surface the skipped inventory as a warning.
    match fs::metadata(&directory) {
        Ok(metadata) if !metadata.is_dir() => {
            return vec![advisory_iterator_warning(format!(
                "could not inspect iterator directory {}: not a directory",
                directory.display()
            ))];
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            return vec![advisory_iterator_warning(format!(
                "could not inspect iterator directory {}: {error}",
                directory.display()
            ))];
        }
    }
    let iterator_names = match Iter::list(repo) {
        Ok(names) => names,
        Err(error) => {
            return vec![advisory_iterator_warning(format!(
                "could not inspect iterator directory {}: {error}",
                directory.display()
            ))];
        }
    };
    let mut warnings = Vec::new();
    for iterator_name in iterator_names {
        match Iter::read(repo, &iterator_name) {
            Ok(iterator) if iterator.source.references_local_covering(name) => {
                let cleanup = format!("covmap rm iterator {}", posix_shell_quote(&iterator.name));
                warnings.push(format!(
                    "iterator '{}' references covering '{name}' and remains usable after removal; optional cleanup: {cleanup}",
                    iterator.name,
                ));
            }
            Ok(_) => {}
            Err(error) => warnings.push(advisory_iterator_warning(format!(
                "could not inspect iterator '{}' at {}: {error}",
                iterator_name,
                directory.join(&iterator_name).display()
            ))),
        }
    }
    warnings
}

fn covering_dependency_error(
    name: &str,
    dependencies: &[CoveringConnectionDependency],
) -> io::Error {
    let mut lines = vec![format!(
        "cannot remove covering '{name}'; dependent local connections exist:"
    )];
    for connection in dependencies {
        let cleanup = format!(
            "covmap rm connection {}",
            posix_shell_quote(&connection.name)
        );
        lines.push(format!(
            "  connection '{}' ({}) — run {}",
            connection.name,
            connection.side.description(),
            cleanup
        ));
    }
    lines.push("remove the listed connections, then retry".to_string());
    io::Error::new(io::ErrorKind::InvalidInput, lines.join("\n"))
}

fn remove_covering(repo: &Repo, requested_name: &str) -> io::Result<CoveringRemoval> {
    let (name, was_head) = if requested_name == "HEAD" {
        (repo.read_head()?, true)
    } else {
        crate::repo::validate_covering_name(requested_name)?;
        let name = requested_name.to_string();
        // Explicit-name removal does not depend on HEAD being readable; a
        // missing or malformed HEAD only suppresses the unborn-default note.
        let was_head = repo.read_head().ok().as_deref() == Some(name.as_str());
        (name, was_head)
    };
    // Read the target before scanning dependencies so a missing or malformed
    // target is reported and preserved without doing unrelated work.
    if let Err(error) = Covering::read(repo, &name) {
        if error.kind() == io::ErrorKind::NotFound {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no such covering '{name}'"),
            ));
        }
        return Err(error);
    }
    let dependencies = discover_covering_connection_dependencies(repo, &name)?;
    if !dependencies.is_empty() {
        return Err(covering_dependency_error(&name, &dependencies));
    }
    let iterator_warnings = discover_covering_iterator_warnings(repo, &name);
    let had_selection_policy = repo.selection_dir(&name)?.is_dir();
    // Re-read in the deletion primitive to revalidate the ref immediately
    // before mutation; this deliberate double parse preserves corrupt state.
    let covering = Covering::remove(repo, &name)?;
    Ok(CoveringRemoval {
        covering,
        was_head,
        had_selection_policy,
        iterator_warnings,
    })
}

const RM_KINDS: &str = "covering, connection, link, iterator, peer";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn one_arg<'a>(args: &'a [String], usage: &str) -> io::Result<&'a str> {
    match args {
        [value] => Ok(value),
        _ => Err(invalid(usage)),
    }
}

fn cmd_rm(args: &[String]) -> io::Result<u8> {
    let (kind, identity) = args
        .split_first()
        .ok_or_else(|| invalid(format!("rm requires a kind; valid kinds: {RM_KINDS}")))?;
    match kind.as_str() {
        "covering" => rm_covering(identity),
        "connection" => rm_connection(identity),
        "link" => rm_link(identity),
        "iterator" => rm_iterator(identity),
        "peer" => rm_peer(identity),
        _ => Err(invalid(format!(
            "rm: unknown kind '{kind}'; valid kinds: {RM_KINDS}"
        ))),
    }
}

fn rm_covering(args: &[String]) -> io::Result<u8> {
    let name = one_arg(args, "rm covering <C>")?;
    let repo = current_repo()?;
    let removed = remove_covering(&repo, name)?;
    println!(
        "removed covering '{}'; it had {} segment(s)",
        removed.covering.name,
        removed.covering.entries.len()
    );
    for warning in &removed.iterator_warnings {
        eprintln!("warning: {warning}");
    }
    if removed.had_selection_policy {
        eprintln!(
            "note: objects and selection policy for '{}' were retained; `covmap cover {}` will reuse that policy",
            removed.covering.name, removed.covering.name
        );
    } else {
        eprintln!(
            "note: objects were retained; no covering-specific selection policy for '{}' was present",
            removed.covering.name
        );
    }
    if removed.was_head {
        eprintln!(
            "note: HEAD still names removed covering '{}'; the default is unborn until `covmap cover` recreates it",
            removed.covering.name
        );
    }
    eprintln!("note: inbound connections stored in another repository cannot be discovered here");
    if repo.dot().join("report.html").is_file() {
        eprintln!("warning: .covmap/report.html may be stale; regenerate it with `covmap html`");
    }
    Ok(0)
}

// ---- hydrate --------------------------------------------------------------

fn cmd_hydrate(args: &[String]) -> io::Result<u8> {
    if args.len() > 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "hydrate [<covering>]",
        ));
    }
    let repo = current_repo()?;
    let coverings = match args.first() {
        Some(name) => vec![resolve_covering(&repo, name)?],
        None => Covering::list(&repo)?
            .into_iter()
            .map(|name| Covering::read(&repo, &name))
            .collect::<io::Result<Vec<_>>>()?,
    };
    if coverings.is_empty() {
        println!("hydrate: no coverings");
        return Ok(0);
    }

    let mut present = 0usize;
    let mut written = 0usize;
    let mut errors = 0usize;
    for covering in coverings {
        for issue in covering::partition_issues(&covering) {
            eprintln!("hydrate: covering {} {issue}", covering.name);
            errors += 1;
        }
        let mut by_file: BTreeMap<&str, Vec<&CoveringEntry>> = BTreeMap::new();
        for entry in &covering.entries {
            by_file.entry(entry.file.as_str()).or_default().push(entry);
        }
        for (file, entries) in by_file {
            let lines = match cache::source_lines(&repo, file) {
                Ok(lines) => lines,
                Err(error) => {
                    eprintln!("hydrate: covering {}: {error}", covering.name);
                    errors += 1;
                    continue;
                }
            };
            for entry in entries {
                match cache::hydrate_entry_from_lines(&repo, entry, &lines) {
                    Ok(HydrateOutcome::Present) => present += 1,
                    Ok(HydrateOutcome::Written) => written += 1,
                    Err(error) => {
                        let hint = hydrate_recovery_hint(&error);
                        eprintln!(
                            "hydrate: covering {} {}: {error}{hint}",
                            covering.name,
                            entry.loc()
                        );
                        errors += 1;
                    }
                }
            }
        }
    }
    if errors == 0 {
        println!("hydrate: {written} written, {present} already present");
        Ok(0)
    } else {
        eprintln!("hydrate: {errors} issue(s)");
        Ok(1)
    }
}

fn hydrate_recovery_hint(error: &io::Error) -> &'static str {
    let message = error.to_string();
    if message.contains("source drift") || message.contains("source range") {
        "; restore matching source, or repair the covering with `covmap recut` or `covmap recut --remap`"
    } else if message.contains("cannot read source") || message.contains("is not UTF-8") {
        "; restore the covered source, or deliberately remove it from the covering"
    } else {
        ""
    }
}

fn print_cache_warnings(covering: &str, warnings: Vec<String>) {
    for warning in warnings {
        eprintln!("warning: covering {covering}: {warning}");
    }
}

// ---- shared connection helpers --------------------------------------------

/// Render a connection's two coverings without exposing the repository's
/// absolute path for a same-repository target.
fn connection_route(repo: &Repo, k: &Connection) -> String {
    if k.target_peer == peer::SELF {
        format!("{} -> {} (self-map)", k.source_covering, k.target_covering)
    } else {
        let suffix = match peer::resolve(repo, &k.target_peer) {
            Ok(_) => String::new(),
            Err(error) => format!(" (unavailable: {error})"),
        };
        format!(
            "{} -> {}:{}{}",
            k.source_covering, k.target_peer, k.target_covering, suffix
        )
    }
}

fn resolve_target_repo(repo: &Repo, k: &Connection) -> io::Result<Repo> {
    peer::resolve(repo, &k.target_peer)
}

// ---- label ----------------------------------------------------------------

fn cmd_label(args: &[String]) -> io::Result<u8> {
    if args.len() < 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "label <covering>:<address> <label>",
        ));
    }
    let (covname, prefix) = parse_addr(&args[0]);
    let covname = covname.unwrap_or_else(|| "HEAD".to_string());
    let new_label = args[1].clone();
    let repo = current_repo()?;
    let mut c = resolve_covering(&repo, &covname)?;
    let idx = covering::resolve_segment(&c, &prefix)?;
    let old = c.entries[idx].hash.clone();
    let new_hash = covering::relabel(&mut c, idx, &new_label)?;
    c.write(&repo)?;
    println!(
        "{} -> {}  (label '{}' in covering '{}')",
        old, new_hash, new_label, c.name
    );
    Ok(0)
}

// ---- name -----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameImpactSide {
    Source,
    Target,
    Both,
}

impl NameImpactSide {
    fn description(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
            Self::Both => "source and target",
        }
    }
}

#[derive(Clone, Debug)]
struct NameImpact {
    connection: String,
    side: NameImpactSide,
    old_a: String,
    old_b: String,
    note: String,
    repair: NameRepair,
}

#[derive(Clone, Debug)]
enum NameRepair {
    Ready { a: String, b: String },
    BrokenFar,
    Collision { a: String, b: String },
    NoReplacement,
}

/// Find exact `@old` endpoints in connections stored in this repository.
/// A connection stored elsewhere and pointing into this covering is
/// intentionally undiscoverable from local state.
fn discover_name_impacts(
    repo: &Repo,
    covering: &Covering,
    old_name: &str,
    new_name: Option<&str>,
) -> io::Result<Vec<NameImpact>> {
    let old_endpoint = format!("@{old_name}");
    let new_endpoint = new_name.map(|n| format!("@{n}"));
    let mut impacts = Vec::new();

    for connection_name in Connection::list(repo)? {
        let k = Connection::read(repo, &connection_name)?;
        let source_is_covering = k.source_covering == covering.name;
        let target_is_covering = k.target_peer == peer::SELF && k.target_covering == covering.name;
        let affected: Vec<_> = k
            .links
            .iter()
            .filter_map(|link| {
                let source_affected = source_is_covering && link.a == old_endpoint;
                let target_affected = target_is_covering && link.b == old_endpoint;
                (source_affected || target_affected).then_some((
                    link,
                    source_affected,
                    target_affected,
                ))
            })
            .collect();
        if affected.is_empty() {
            continue;
        }

        // Load each covering at most once for this connection. The covering
        // being renamed is already available in its pre-rename state.
        let source_covering = if affected.iter().any(|(_, source, _)| !source) {
            if source_is_covering {
                Some(covering.clone())
            } else {
                Covering::read(repo, &k.source_covering).ok()
            }
        } else {
            None
        };
        let target_covering = if affected.iter().any(|(_, _, target)| !target) {
            if target_is_covering {
                Some(covering.clone())
            } else {
                resolve_target_repo(repo, &k)
                    .ok()
                    .and_then(|target| Covering::read(&target, &k.target_covering).ok())
            }
        } else {
            None
        };

        for (link, source_affected, target_affected) in affected {
            let side = if source_affected {
                if target_affected {
                    NameImpactSide::Both
                } else {
                    NameImpactSide::Source
                }
            } else {
                NameImpactSide::Target
            };
            let repair = match &new_endpoint {
                None => NameRepair::NoReplacement,
                Some(endpoint) => {
                    let a = if source_affected {
                        endpoint.clone()
                    } else {
                        link.a.clone()
                    };
                    let b = if target_affected {
                        endpoint.clone()
                    } else {
                        link.b.clone()
                    };
                    let source_resolves = source_affected
                        || source_covering
                            .as_ref()
                            .is_some_and(|c| covering::endpoint_resolves(c, &link.a));
                    let target_resolves = target_affected
                        || target_covering
                            .as_ref()
                            .is_some_and(|c| covering::endpoint_resolves(c, &link.b));

                    if !source_resolves || !target_resolves {
                        NameRepair::BrokenFar
                    } else if k
                        .links
                        .iter()
                        .any(|existing| existing.a == a && existing.b == b)
                    {
                        NameRepair::Collision { a, b }
                    } else {
                        NameRepair::Ready { a, b }
                    }
                }
            };

            impacts.push(NameImpact {
                connection: k.name.clone(),
                side,
                old_a: link.a.clone(),
                old_b: link.b.clone(),
                note: link.note.clone(),
                repair,
            });
        }
    }
    Ok(impacts)
}

fn posix_shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn link_command(connection: &str, a: &str, b: &str, note: &str) -> String {
    let mut command = format!(
        "covmap link {} {} {}",
        posix_shell_quote(connection),
        posix_shell_quote(a),
        posix_shell_quote(b)
    );
    if !note.is_empty() {
        command.push_str(" -m ");
        command.push_str(&posix_shell_quote(note));
    }
    command
}

fn rm_link_command(connection: &str, a: &str, b: &str) -> String {
    format!(
        "covmap rm link {} {} {}",
        posix_shell_quote(connection),
        posix_shell_quote(a),
        posix_shell_quote(b)
    )
}

fn render_name_impacts(impacts: &[NameImpact], old_name: &str) -> String {
    if impacts.is_empty() {
        return format!(
            "no connection refs stored in this repository use exact endpoint '@{old_name}'"
        );
    }
    let mut lines = Vec::new();
    let mut link_commands = Vec::new();
    let mut rm_commands = Vec::new();
    let mut reported_ready = Vec::new();

    for impact in impacts {
        let ready_key = (impact.connection.as_str(), impact.side);
        if !matches!(impact.repair, NameRepair::Ready { .. })
            || !reported_ready.contains(&ready_key)
        {
            lines.push(format!(
                "connection '{}': stored {} endpoint '@{}' is now broken",
                impact.connection,
                impact.side.description(),
                old_name
            ));
        }
        match &impact.repair {
            NameRepair::Ready { a, b } => {
                reported_ready.push(ready_key);
                link_commands.push(link_command(&impact.connection, a, b, &impact.note));
                rm_commands.push(rm_link_command(
                    &impact.connection,
                    &impact.old_a,
                    &impact.old_b,
                ));
            }
            NameRepair::BrokenFar => {
                lines.push(
                    "  no repair block: the unchanged far endpoint is already broken".to_string(),
                );
            }
            NameRepair::Collision { a, b } => {
                lines.push(format!(
                    "  no repair block: replacement pair {} -> {} already exists",
                    a, b
                ));
            }
            NameRepair::NoReplacement => {
                lines.push(format!(
                    "  remove the stale link with: {}",
                    rm_link_command(&impact.connection, &impact.old_a, &impact.old_b)
                ));
            }
        }
    }

    if !link_commands.is_empty() {
        lines.push("--- covmap repair begin ---".to_string());
        lines.extend(link_commands);
        lines.extend(rm_commands);
        lines.push("--- covmap repair end ---".to_string());
    }
    lines.push(
        "note: inbound connections stored in another repository cannot be discovered here"
            .to_string(),
    );
    lines.join("\n")
}

fn print_name_impacts(impacts: &[NameImpact], old_name: &str) {
    println!("{}", render_name_impacts(impacts, old_name));
}

/// `name <C>:<h|@name> <name|->` — set, rename, or clear a segment's
/// name. The address may itself be a hash prefix or an existing
/// `@name`. A `<name>` of `-` clears it (segment becomes anonymous).
fn cmd_name(args: &[String]) -> io::Result<u8> {
    if args.len() < 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "name <covering>:<hash|@name> <name|->",
        ));
    }
    let (covname, addr) = parse_addr(&args[0]);
    let covname = covname.unwrap_or_else(|| "HEAD".to_string());
    let tag = args[1].as_str();
    let repo = current_repo()?;
    let mut c = resolve_covering(&repo, &covname)?;
    let idx = covering::resolve_segment(&c, &addr)?;
    let old = c.entries[idx].name.clone();
    let before = c.clone();
    let new_name = if tag == "-" { None } else { Some(tag) };
    covering::set_name(&mut c, idx, new_name)?;
    let impacts = match old.as_deref() {
        Some(old_name) if new_name != Some(old_name) => {
            discover_name_impacts(&repo, &before, old_name, new_name)?
        }
        _ => Vec::new(),
    };
    c.write(&repo)?;
    let h = covering::short_hash(&c.entries[idx].hash);
    match (old.as_deref(), new_name) {
        (None, Some(n)) => println!("named {h} -> @{n}"),
        (Some(o), Some(n)) if o != n => {
            println!("renamed @{o} -> @{n} in covering '{}'", c.name);
            print_name_impacts(&impacts, o);
        }
        (Some(o), Some(_)) => println!("@{o} (unchanged)"),
        (Some(o), None) => {
            println!("cleared @{o} from {h} in covering '{}'", c.name);
            print_name_impacts(&impacts, o);
        }
        (None, None) => println!("{h} (already anonymous)"),
    }
    Ok(0)
}

// ---- annotate -------------------------------------------------------------

/// `annotate <C>:<addr> [-m <msg>]... | -` — set, replace, clear, or print a
/// segment's free-form message. With no `-m` (and no `-`), prints the current
/// message. Repeated `-m` join as blank-line-separated paragraphs (git
/// convention). A lone `-` clears the message. `<addr>` is any segment
/// address (`@name`, hash prefix, or `file:line[:col]`).
fn cmd_annotate(args: &[String]) -> io::Result<u8> {
    let addr_arg = args.first().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "annotate <covering>:<addr> [-m <msg>]... | -",
        )
    })?;
    // Repeated -m/--message values are paragraphs; exactly one bare `-`
    // clears; no message arguments means read.
    let message_args = &args[1..];
    let clear = matches!(message_args, [arg] if arg == "-");
    let message = if clear {
        MessageInput::Explicit(String::new())
    } else {
        parse_message_input(message_args)
            .map_err(|error| io::Error::new(error.kind(), format!("annotate: {error}")))?
    };

    let (covname, addr) = parse_addr(addr_arg);
    let covname = covname.unwrap_or_else(|| "HEAD".to_string());
    let repo = current_repo()?;
    let mut c = resolve_covering(&repo, &covname)?;
    let idx = covering::resolve_segment(&c, &addr)?;
    let h = covering::short_hash(&c.entries[idx].hash).to_string();

    // Read mode: no -m and no `-`.
    if message == MessageInput::Absent {
        match &c.entries[idx].message {
            Some(m) => {
                println!("{m}");
                return Ok(0);
            }
            None => {
                eprintln!("{h} (no message)");
                return Ok(1);
            }
        }
    }

    let new_message = message.into_option().unwrap_or_default();
    covering::set_message(&mut c, idx, Some(&new_message));
    c.write(&repo)?;
    match &c.entries[idx].message {
        Some(_) => println!("annotated {h}"),
        None => println!("cleared message from {h}"),
    }
    Ok(0)
}

// ---- split ----------------------------------------------------------------

fn resolve_split_selector(repo: &Repo, raw: &str) -> io::Result<(Covering, covering::SplitScope)> {
    let covering_names = Covering::list(repo)?;
    let (covering_name, selector) = match raw.split_once(':') {
        Some((candidate, rest))
            if candidate == "HEAD" || covering_names.iter().any(|name| name == candidate) =>
        {
            (candidate.to_string(), rest.to_string())
        }
        _ => ("HEAD".to_string(), raw.to_string()),
    };
    let covering = resolve_covering(repo, &covering_name)?;
    let scope = if selector.starts_with('@') || selector.contains(':') {
        covering::SplitScope::Segment(covering::resolve_segment(&covering, &selector)?)
    } else if covering.covered_files().contains(&selector) {
        covering::SplitScope::File(selector)
    } else {
        covering::SplitScope::Segment(covering::resolve_segment(&covering, &selector)?)
    };
    Ok((covering, scope))
}

fn split_impact_warning(
    connection: &str,
    side: NameImpactSide,
    endpoint: &str,
    group: &covering::SplitGroup,
) -> Option<String> {
    if let Some(name) = &group.original.name {
        let named = format!("@{name}");
        if endpoint == named {
            return Some(format!(
                "warning: connection '{connection}': {} name endpoint '{named}' will narrow from {} to {}",
                side.description(),
                group.original.range(),
                group.fragments[0].range()
            ));
        }
    }
    (endpoint == group.original.hash).then(|| {
        format!(
            "warning: connection '{connection}': {} hash endpoint '{}' will become broken after subdividing {}",
            side.description(),
            group.original.hash,
            group.original.range()
        )
    })
}

fn discover_split_warnings(
    repo: &Repo,
    covering: &Covering,
    plan: &covering::SplitPlan,
) -> io::Result<Vec<String>> {
    let mut warnings = Vec::new();
    for connection_name in Connection::list(repo)? {
        let connection = Connection::read(repo, &connection_name)?;
        let source_local = connection.source_covering == covering.name;
        let target_local =
            connection.target_peer == peer::SELF && connection.target_covering == covering.name;
        if !source_local && !target_local {
            continue;
        }
        for link in &connection.links {
            let local_endpoints = [
                (NameImpactSide::Source, source_local, &link.a),
                (NameImpactSide::Target, target_local, &link.b),
            ];
            for (side, is_local, endpoint) in local_endpoints {
                if !is_local {
                    continue;
                }
                for group in &plan.groups {
                    if let Some(warning) =
                        split_impact_warning(&connection.name, side, endpoint, group)
                    {
                        if !warnings.contains(&warning) {
                            warnings.push(warning);
                        }
                    }
                }
            }
        }
    }
    Ok(warnings)
}

fn print_split_warnings(warnings: &[String]) {
    for warning in warnings {
        println!("{warning}");
    }
    if !warnings.is_empty() {
        println!(
            "note: inbound connections stored in another repository cannot be discovered here"
        );
    }
}

fn print_split_plan(plan: &covering::SplitPlan) {
    for group in &plan.groups {
        println!(
            "split {} {} ->",
            covering::short_hash(&group.original.hash),
            group.original.loc()
        );
        for (index, fragment) in group.fragments.iter().enumerate() {
            let mut inherited = Vec::new();
            if index == 0 {
                if let Some(name) = &fragment.name {
                    inherited.push(format!("@{name}"));
                }
                if fragment.message.is_some() {
                    inherited.push("message".to_string());
                }
            }
            let suffix = if inherited.is_empty() {
                String::new()
            } else {
                format!("  inherited {}", inherited.join(", "))
            };
            println!(
                "  {}  {}  {}{}",
                covering::short_hash(&fragment.hash),
                fragment.label,
                fragment.loc(),
                suffix
            );
        }
    }
    for existing in &plan.existing_cuts {
        println!(
            "existing cut: {}:{} (already satisfied)",
            plan.file,
            covering::fmt_pos(*existing)
        );
    }
}

fn cmd_split(args: &[String]) -> io::Result<u8> {
    if args.len() < 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "split <covering>:<segment|file> <cut> [<cut> ...]",
        ));
    }
    let repo = current_repo()?;
    let (mut c, scope) = resolve_split_selector(&repo, &args[0])?;
    let cuts = args[1..]
        .iter()
        .map(|raw| {
            parse_line_col(raw)
                .map(|(line, col)| covering::Pos { line, col })
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "split cut '{raw}' is not line[:column]; split accepts cuts only. \
                             Apply metadata afterward with `covmap label`, `covmap name`, or \
                             `covmap annotate`"
                        ),
                    )
                })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let plan = covering::plan_split_many(&repo, &c, scope, &cuts)?;
    let warnings = discover_split_warnings(&repo, &c, &plan)?;
    print_split_warnings(&warnings);
    if plan.is_noop() {
        print_split_plan(&plan);
        println!("split: no changes");
        return Ok(0);
    }
    covering::apply_split_plan(&repo, &mut c, &plan)?;
    c.write(&repo)?;
    print_split_plan(&plan);
    Ok(0)
}

// ---- recut ----------------------------------------------------------------

fn cmd_recut(args: &[String]) -> io::Result<u8> {
    let mut remap = false;
    let mut addr: Option<String> = None;
    let mut threshold = 0.4f64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--remap" => remap = true,
            "--threshold" => {
                let v = args.get(i + 1).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--threshold needs a value")
                })?;
                threshold = v.parse().map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--threshold must be a number in [0,1]",
                    )
                })?;
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("recut: unexpected flag '{other}'"),
                ));
            }
            other => {
                if addr.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "recut accepts a single address",
                    ));
                }
                addr = Some(other.to_string());
            }
        }
        i += 1;
    }
    if remap {
        return cmd_recut_remap(addr.as_deref(), threshold);
    }
    let addr = addr
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "recut <covering>:<address>"))?;
    let (covname, prefix) = parse_addr(&addr);
    let covname = covname.unwrap_or_else(|| "HEAD".to_string());
    let repo = current_repo()?;
    let mut c = resolve_covering(&repo, &covname)?;
    // Accept either a hash prefix or an `@name` segment address.
    let idx = covering::resolve_segment(&c, &prefix)?;
    let old = c.entries[idx].hash.clone();
    let new_hash = covering::recut(&repo, &mut c, idx)?;
    c.write(&repo)?;
    if old == new_hash {
        println!("{} (unchanged)", old);
    } else {
        println!("{} -> {}", old, new_hash);
    }
    Ok(0)
}

/// `recut --remap [<C>[:<addr>]]` — diff-remap. Reconstruct each covered
/// file from the covering, diff against the bytes on disk, and re-fit
/// every segment's boundaries through the unchanged regions, refreshing
/// content and preserving names so connections carry forward. Per-file
/// all-or-nothing: a file whose boundaries fall in changed regions is
/// left untouched and its segments reported as unresolved. With an address
/// `<C>:<addr>` only that segment's file is remapped; otherwise every
/// drifted file in the covering is.
fn remap_scope(repo: &Repo, addr: Option<&str>) -> io::Result<(String, Option<String>)> {
    match addr {
        Some("HEAD") => Ok(("HEAD".to_string(), None)),
        Some(a) => {
            if crate::repo::valid_covering_name(a) && repo.covering_exists(a)? {
                return Ok((a.to_string(), None));
            }
            let (cn, seg) = parse_addr(a);
            let covname = cn.unwrap_or_else(|| "HEAD".to_string());
            let c = resolve_covering(repo, &covname)?;
            let idx = covering::resolve_segment(&c, &seg)?;
            Ok((covname, Some(c.entries[idx].file.clone())))
        }
        None => Ok(("HEAD".to_string(), None)),
    }
}

fn cmd_recut_remap(addr: Option<&str>, threshold: f64) -> io::Result<u8> {
    let repo = current_repo()?;
    let (covname, only_file) = remap_scope(&repo, addr)?;
    let mut c = resolve_covering(&repo, &covname)?;

    // Group entry indices by file.
    let mut files: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (i, e) in c.entries.iter().enumerate() {
        files.entry(e.file.clone()).or_default().push(i);
    }

    let mut healed_files = 0usize;
    let mut total_refreshed = 0usize;
    let mut unresolved_count = 0usize;
    // Accumulate the rebuilt entry list; replace whole files atomically.
    let mut new_entries: Vec<CoveringEntry> = Vec::with_capacity(c.entries.len());
    // Process files in covering order so the rebuilt list stays ordered.
    let mut handled: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for e in &c.entries {
        if handled.contains(&e.file) {
            continue;
        }
        handled.insert(e.file.clone());
        let file = &e.file;
        let idxs = &files[file];
        let old_entries: Vec<CoveringEntry> = idxs.iter().map(|&i| c.entries[i].clone()).collect();

        if let Some(target) = &only_file {
            if file != target {
                new_entries.extend(old_entries);
                continue;
            }
        }

        // Reconstruct O from the covering; read N from disk.
        let mut ordered = old_entries.clone();
        ordered.sort_by_key(|e| e.sort_key());
        let mut o_lines: Vec<String> = Vec::new();
        let mut reconstruct_error: Option<io::Error> = None;
        for oe in &ordered {
            match cache::read_recorded_content(&repo, oe) {
                Ok(content) => {
                    for piece in content.split_inclusive('\n') {
                        o_lines.push(piece.to_string());
                    }
                }
                Err(error) => {
                    reconstruct_error = Some(error);
                    break;
                }
            }
        }
        let abs = repo.root.join(file);
        let n_lines = match walk::read_text_lines(&abs) {
            Ok(Some(l)) => l,
            _ => {
                eprintln!("{file}: cannot read as UTF-8 — skipped");
                new_entries.extend(old_entries);
                continue;
            }
        };
        if let Some(error) = reconstruct_error {
            eprintln!("{file}: {error} — skipped");
            new_entries.extend(old_entries);
            continue;
        }

        match covering::remap_file(&old_entries, &o_lines, &n_lines) {
            Ok(fr) => {
                for (entry, content) in &fr.entries {
                    let seg = Segment {
                        file: entry.file.clone(),
                        a: entry.a,
                        b: entry.b,
                        label: entry.label.clone(),
                        content: content.clone(),
                    };
                    segment::write_object(&repo.objects_dir(), &seg)?;
                }
                total_refreshed += fr.refreshed;
                if fr.refreshed > 0 {
                    healed_files += 1;
                    println!(
                        "{file}: remapped {} segment(s) ({} refreshed, {} unchanged)",
                        fr.entries.len(),
                        fr.refreshed,
                        fr.unchanged
                    );
                    // Name the segments whose line range actually moved
                    // (old..b -> new..b), so a refresh is easy to confirm
                    // without re-reading `ls -l`. Pair old vs new by position:
                    // remap_file emits entries sorted by start, so sort the
                    // old ones the same way.
                    let mut old_sorted = old_entries.clone();
                    old_sorted.sort_by_key(|e| e.sort_key());
                    for (old, (new, _)) in old_sorted.iter().zip(fr.entries.iter()) {
                        if (old.a, old.b) != (new.a, new.b) {
                            let who = new
                                .name
                                .as_deref()
                                .map(|n| format!("@{n}"))
                                .unwrap_or_else(|| covering::short_hash(&new.hash).to_string());
                            println!("    {who}: {}..{} -> {}..{}", old.a, old.b, new.a, new.b);
                        }
                    }
                }
                new_entries.extend(fr.entries.into_iter().map(|(e, _)| e));
            }
            Err(covering::RemapError::NotDrifted) => {
                new_entries.extend(old_entries);
            }
            Err(covering::RemapError::CharLevel(locs)) => {
                eprintln!(
                    "{file}: has character-level segment(s) ({}) — diff-remap handles \
                     line-aligned segments only; left untouched",
                    locs.join(", ")
                );
                unresolved_count += locs.len();
                new_entries.extend(old_entries);
            }
            Err(covering::RemapError::Unresolved(items)) => {
                eprintln!(
                    "{file}: {} segment boundary(ies) fall in changed regions — left \
                     untouched. Fingerprint proposals (confirm manually; nothing \
                     was changed):",
                    items.len()
                );
                unresolved_count += items.len();
                for it in &items {
                    let who = it
                        .name
                        .as_deref()
                        .map(|n| format!("@{n}"))
                        .unwrap_or_else(|| {
                            format!("{} ({})", covering::short_hash(&it.hash), it.loc())
                        });
                    // Read the segment's recorded content and rank candidate
                    // locations in the new file. Propose-only.
                    let target = match cache::read_recorded_content(&repo, it) {
                        Ok(c) => c,
                        Err(error) => {
                            eprintln!("  {who}: {error}");
                            continue;
                        }
                    };
                    let cands = crate::fingerprint::locate(&target, &n_lines, 3);
                    let shown: Vec<_> = cands.iter().filter(|c| c.score >= threshold).collect();
                    if shown.is_empty() {
                        eprintln!("  {who}: no candidate ≥ {:.2}", threshold);
                    } else {
                        for c in shown {
                            eprintln!(
                                "  {who}: {}:{}..{}  ({:.0}% match)  — add the replacement link, then remove the stale link",
                                file,
                                c.a,
                                c.b,
                                c.score * 100.0
                            );
                        }
                    }
                }
                new_entries.extend(old_entries);
            }
        }
    }

    c.entries = new_entries;
    c.write(&repo)?;
    println!(
        "remap: {healed_files} file(s) healed, {total_refreshed} segment(s) refreshed, \
         {unresolved_count} unresolved"
    );
    Ok(if unresolved_count > 0 { 1 } else { 0 })
}

// ---- merge ----------------------------------------------------------------

fn cmd_merge(args: &[String]) -> io::Result<u8> {
    if args.len() < 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "merge <covering>:<address1> <covering>:<address2> [<label>]",
        ));
    }
    let (cn1, p1) = parse_addr(&args[0]);
    let (cn2, p2) = parse_addr(&args[1]);
    let cn1 = cn1.unwrap_or_else(|| "HEAD".to_string());
    let cn2 = cn2.unwrap_or_else(|| "HEAD".to_string());
    if cn1 != cn2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "merge: both segments must be in the same covering",
        ));
    }
    let label = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| DEFAULT_LABEL.to_string());
    let repo = current_repo()?;
    let mut c = resolve_covering(&repo, &cn1)?;
    let i1 = covering::resolve_segment(&c, &p1)?;
    let i2 = covering::resolve_segment(&c, &p2)?;
    let h1 = c.entries[i1].hash.clone();
    let h2 = c.entries[i2].hash.clone();
    let h = covering::merge(&repo, &mut c, i1, i2, &label)?;
    c.write(&repo)?;
    println!("merged {} + {} -> {}", h1, h2, h);
    Ok(0)
}

// ---- link -----------------------------------------------------------------

/// A link endpoint is resolved against the connection's own source/target
/// covering, so a `<C>:` covering prefix is redundant there. For consistency
/// with every other segment-address command, we accept it and strip it —
/// but *only* when `<C>` names this side's covering. Anything else (a bare
/// `@name`/hash, or a positional `file:line[:col]` address, which also
/// contains `:`) is returned untouched so it resolves as before.
fn strip_side_covering<'a>(arg: &'a str, side_covering: &str) -> &'a str {
    match arg.split_once(':') {
        Some((c, rest)) if c == side_covering => rest,
        _ => arg,
    }
}

fn parse_link_args(args: &[String]) -> io::Result<(&str, &str, &str, Option<String>)> {
    // Keep parsing separate from repository mutation so message-flag behavior
    // can be tested without constructing a repository fixture.
    if args.len() < 3 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "link <connection> <A> <B> [-m <msg>]...",
        ));
    }
    let note = parse_message_input(&args[3..])
        .map_err(|error| io::Error::new(error.kind(), format!("link: {error}")))?;
    Ok((&args[0], &args[1], &args[2], note.into_option()))
}

fn cmd_link(args: &[String]) -> io::Result<u8> {
    let (kname, ha_in, hb_in, note) = parse_link_args(args)?;
    // `None` = no -m/--message flag (leave an existing note alone); `Some` =
    // a note was given (set or replace it), even if it is the empty string.
    let repo = current_repo()?;
    let mut k = Connection::read(&repo, kname)?;
    let src = Covering::read(&repo, &k.source_covering)?;
    // Resolve each endpoint to a segment. The stored endpoint is the segment's
    // name (`@name`) when it is named — so the link survives content
    // edits — otherwise its segment hash (legacy / anonymous segments).
    // A redundant `<C>:` prefix naming this side's own covering is accepted
    // and stripped, so `link` reads like every other segment-address command.
    let ia = covering::resolve_segment(&src, strip_side_covering(ha_in, &k.source_covering))?;
    let ha = src.entries[ia].endpoint();

    let tgt_repo = resolve_target_repo(&repo, &k)?;
    let tgt = Covering::read(&tgt_repo, &k.target_covering)?;
    let ib = covering::resolve_segment(&tgt, strip_side_covering(hb_in, &k.target_covering))?;
    let hb = tgt.entries[ib].endpoint();

    // Re-linking an existing pair is not an error: it updates the note when
    // one is given (a bare re-link is a harmless idempotence check that keeps
    // the existing note). A brand-new pair is appended.
    if let Some(p) = k.links.iter_mut().find(|p| p.a == ha && p.b == hb) {
        match note {
            Some(new) if new != p.note => {
                p.note = new;
                k.write(&repo)?;
                println!("updated note on {} -> {}", ha, hb);
            }
            _ => eprintln!("(link already present)"),
        }
        return Ok(0);
    }
    k.links.push(Link {
        a: ha.clone(),
        b: hb.clone(),
        note: note.unwrap_or_default(),
    });
    k.write(&repo)?;
    println!("linked {} -> {}", ha, hb);
    Ok(0)
}

fn rm_link(args: &[String]) -> io::Result<u8> {
    if args.len() != 3 {
        let mut message = "rm link <K> <A> <B>".to_string();
        if let [connection] = args {
            message.push_str(&format!(
                "\nto remove the whole connection, run: covmap rm connection {}",
                posix_shell_quote(connection)
            ));
        }
        return Err(invalid(message));
    }
    let (kname, ha_in, hb_in) = (&args[0], &args[1], &args[2]);
    let repo = current_repo()?;
    let mut k = Connection::read(&repo, kname)?;
    // Accept either a segment address (hash prefix / `@name`, resolved
    // against the covering to the segment's stored endpoint) or a literal
    // link-endpoint prefix (covers links whose segment has since vanished).
    let ha = resolve_endpoint_arg(&repo, &k, ha_in, true)?;
    let hb = resolve_endpoint_arg(&repo, &k, hb_in, false)?;
    let before = k.links.len();
    k.links.retain(|p| !(p.a == ha && p.b == hb));
    if k.links.len() == before {
        eprintln!("(no such link)");
        return Ok(1);
    }
    k.write(&repo)?;
    println!("removed link '{ha}' -> '{hb}' from connection '{}'", k.name);
    Ok(0)
}

/// Resolve an `rm link` endpoint argument to the exact string stored in
/// a link. Tries, in order: (1) `@name` literal already present in a
/// link; (2) resolving the arg against the relevant covering to a segment
/// endpoint; (3) prefix-matching the raw link endpoints (legacy hashes,
/// or segments that have since disappeared). `source_side` picks the A or
/// B column of each link.
fn resolve_endpoint_arg(
    repo: &Repo,
    k: &Connection,
    arg: &str,
    source_side: bool,
) -> io::Result<String> {
    // (1) exact @name endpoint already present?
    if arg.starts_with('@')
        && k.links.iter().any(|p| {
            let ep = if source_side { &p.a } else { &p.b };
            ep == arg
        })
    {
        return Ok(arg.to_string());
    }
    // (2) resolve against the covering on the relevant side. Accept and strip
    // a redundant `<C>:` prefix naming that side's own covering (as `link` does).
    let side_covering = if source_side {
        &k.source_covering
    } else {
        &k.target_covering
    };
    let addr = strip_side_covering(arg, side_covering);
    let cov = if source_side {
        Covering::read(repo, &k.source_covering)
    } else {
        let tgt_repo = resolve_target_repo(repo, k)?;
        Covering::read(&tgt_repo, &k.target_covering)
    };
    if let Ok(c) = cov {
        if let Ok(idx) = covering::resolve_segment(&c, addr) {
            return Ok(c.entries[idx].endpoint());
        }
    }
    // (3) fall back to raw prefix match against link endpoints.
    resolve_link_hash(k, arg, source_side)
}

fn resolve_link_hash(k: &Connection, prefix: &str, source_side: bool) -> io::Result<String> {
    let mut matches: Vec<&str> = k
        .links
        .iter()
        .map(|p| {
            if source_side {
                p.a.as_str()
            } else {
                p.b.as_str()
            }
        })
        .filter(|h| h.starts_with(prefix))
        .collect();
    matches.sort();
    matches.dedup();
    match matches.len() {
        0 => Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "no link endpoint matches '{prefix}' in connection '{}'",
                k.name
            ),
        )),
        1 => Ok(matches.remove(0).to_string()),
        n => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("ambiguous: {n} link endpoints match '{prefix}'"),
        )),
    }
}

// ---- peer -----------------------------------------------------------------

fn cmd_peer(args: &[String]) -> io::Result<u8> {
    let verb = args.first().map(String::as_str).unwrap_or("ls");
    let repo = current_repo()?;
    match verb {
        "bind" => {
            if args.len() != 3 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "peer bind <alias> <path>",
                ));
            }
            let target = peer::bind(&repo, &args[1], Path::new(&args[2]))?;
            println!("bound peer '{}' -> {}", args[1], target.root.display());
            Ok(0)
        }
        "ls" => {
            if args.len() != 1 {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "peer ls"));
            }
            let bindings = peer::read_bindings(&repo)?;
            let mut aliases = peer::referenced_aliases(&repo)?;
            aliases.extend(bindings.entries.keys().cloned());
            for alias in aliases {
                if alias == peer::SELF {
                    println!(".\tself\t{}", repo.root.display());
                    continue;
                }
                match bindings.entries.get(&alias) {
                    None => println!("{alias}\tunbound\t-"),
                    Some(path) => match peer::resolve(&repo, &alias) {
                        Ok(target) => {
                            println!("{alias}\tbound\t{}", target.root.display());
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {
                            println!("{alias}\tmissing\t{path}");
                        }
                        Err(error) => {
                            println!("{alias}\tinvalid\t{path}");
                            eprintln!("peer {alias}: {error}");
                        }
                    },
                }
            }
            for issue in &bindings.issues {
                println!("-\tinvalid\t{issue}");
            }
            Ok(u8::from(!bindings.issues.is_empty()))
        }
        "rename" => {
            if args.len() != 3 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "peer rename <old> <new>",
                ));
            }
            let rewritten = peer::rename(&repo, &args[1], &args[2])?;
            println!(
                "renamed peer '{}' -> '{}': {} connection ref(s) rewritten",
                args[1], args[2], rewritten
            );
            Ok(0)
        }
        other => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("peer: unknown verb '{other}' (expected bind, ls, or rename)"),
        )),
    }
}

fn rm_peer(args: &[String]) -> io::Result<u8> {
    let alias = one_arg(args, "rm peer <alias>")?;
    let repo = current_repo()?;
    if peer::unbind(&repo, alias)? {
        println!("removed peer binding '{alias}'");
        Ok(0)
    } else {
        eprintln!("(peer '{alias}' was not bound)");
        Ok(1)
    }
}

// ---- connect --------------------------------------------------------------

fn cmd_connect(args: &[String]) -> io::Result<u8> {
    if args.len() < 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "connect <C_A> [<peer>:]<C_B> [<connection-name>]",
        ));
    }
    let src_cov = args[0].clone();
    let target = &args[1];
    let (target_peer, cov_b) = match target.split_once(':') {
        Some((r, c)) => (r.to_string(), c.to_string()),
        None => (".".to_string(), target.to_string()),
    };
    let kname = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| format!("{}__{}", src_cov, cov_b));

    let repo = current_repo()?;
    Covering::read(&repo, &src_cov)?;
    if target_peer != peer::SELF {
        peer::validate_external_alias(&target_peer)?;
    }
    let tgt_repo = peer::resolve(&repo, &target_peer)?;
    Covering::read(&tgt_repo, &cov_b)?;
    let target_peer = if tgt_repo.root == repo.root {
        peer::SELF.to_string()
    } else {
        target_peer
    };

    let k = Connection {
        name: kname.clone(),
        source_covering: src_cov,
        target_peer,
        target_covering: cov_b,
        links: Vec::new(),
    };
    if repo.connections_dir().join(&kname).exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("connection '{kname}' already exists"),
        ));
    }
    k.write(&repo)?;
    println!(
        "created connection '{kname}': {}",
        connection_route(&repo, &k)
    );
    Ok(0)
}

fn rm_connection(args: &[String]) -> io::Result<u8> {
    let name = one_arg(args, "rm connection <K>")?;
    let repo = current_repo()?;
    let k = Connection::remove(&repo, name)?;
    println!(
        "removed connection '{}': {} link(s) from {}",
        k.name,
        k.links.len(),
        connection_route(&repo, &k)
    );
    if repo.dot().join("report.html").is_file() {
        eprintln!("warning: .covmap/report.html may be stale; regenerate it with `covmap html`");
    }
    Ok(0)
}

// ---- prune ----------------------------------------------------------------

fn cmd_prune(args: &[String]) -> io::Result<u8> {
    let kname = args
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "prune <connection>"))?;
    let repo = current_repo()?;
    let mut k = Connection::read(&repo, kname)?;
    let src = Covering::read(&repo, &k.source_covering)?;
    let tgt_repo = resolve_target_repo(&repo, &k)?;
    let tgt = Covering::read(&tgt_repo, &k.target_covering)?;

    let mut kept: Vec<Link> = Vec::new();
    let mut dropped = 0usize;
    for p in &k.links {
        let a_ok = covering::endpoint_resolves(&src, &p.a);
        let b_ok = covering::endpoint_resolves(&tgt, &p.b);
        if a_ok && b_ok {
            kept.push(p.clone());
        } else {
            dropped += 1;
            println!(
                "broken: {} ({}) -> {} ({}): dropped",
                p.a,
                if a_ok {
                    "ok"
                } else {
                    "missing in source covering"
                },
                p.b,
                if b_ok {
                    "ok"
                } else {
                    "missing in target covering"
                }
            );
        }
    }
    k.links = kept;
    k.write(&repo)?;
    println!("prune: {} link(s) dropped, {} kept", dropped, k.links.len());
    Ok(0)
}

// ---- iter -----------------------------------------------------------------

/// Two-level dispatch for `covmap iter`. Grammar is *name-first*:
/// `covmap iter <name> <verb> [args]`, so `covmap iter <name>` is a stable
/// prefix. Bare `covmap iter` lists all iterators; there is no implicit
/// verb (`covmap iter <name>` with no verb is an error that prints the
/// available verbs).
fn cmd_iter(args: &[String]) -> io::Result<u8> {
    if args.is_empty() {
        let repo = current_repo()?;
        let names = Iter::list(&repo)?;
        if names.is_empty() {
            println!("(no iterators yet — run `covmap iter <name> new <source>`)");
            return Ok(0);
        }
        let mut rows: Vec<(String, String, String)> = Vec::new();
        for n in &names {
            let it = Iter::read(&repo, n)?;
            rows.push((n.clone(), it.source.display(), it.summary()));
        }
        let name_w = rows.iter().map(|(n, _, _)| n.len()).max().unwrap_or(0);
        let source_w = rows.iter().map(|(_, s, _)| s.len()).max().unwrap_or(0);
        for (n, source, summary) in &rows {
            println!("{n:<name_w$}  {source:<source_w$}  {summary}");
        }
        return Ok(0);
    }

    let name = args[0].as_str();
    let verb = match args.get(1) {
        Some(v) => v.as_str(),
        None => {
            eprintln!(
                "covmap iter {name} <verb> — no verb given. Verbs: new, next, current, \
                 done, skip, choose, rewind, peek, status, finished\n  \
                 peek          list pending tasks\n  \
                 peek --all    list the complete frozen worklist with state, rationale, and notes"
            );
            return Ok(2);
        }
    };
    let rest = &args[2..];

    match verb {
        "new" => cmd_iter_new(name, rest),
        "next" => cmd_iter_next(name, rest),
        "current" => cmd_iter_current(name, rest),
        "done" => cmd_iter_resolve(name, rest, TaskState::Done),
        "skip" => cmd_iter_resolve(name, rest, TaskState::Skipped),
        "choose" => cmd_iter_choose(name, rest),
        "rewind" => cmd_iter_rewind(name, rest),
        "peek" => cmd_iter_peek(name, rest),
        "status" => no_args(verb, rest).and_then(|_| cmd_iter_status(name)),
        "finished" => no_args(verb, rest).and_then(|_| cmd_iter_finished(name)),
        other => {
            eprintln!(
                "covmap iter {name}: unknown verb '{other}'. Verbs: new, next, current, \
                 done, skip, choose, rewind, peek, status, finished"
            );
            Ok(2)
        }
    }
}

fn print_task(task: &Task, iter: &Iter) {
    match &task.body {
        TaskBody::Segment(_) => println!("{}", task.print_line()),
        TaskBody::Link(link) => {
            let IterSource::Connection {
                source_covering,
                target_peer,
                target_covering,
                ..
            } = &iter.source
            else {
                unreachable!("link task in a covering iterator")
            };
            let target_route = if target_peer == peer::SELF {
                target_covering.clone()
            } else {
                format!("{target_peer}:{target_covering}")
            };
            println!(
                "link {} -> {}",
                link.source.display_handle(),
                link.target.display_handle()
            );
            println!(
                "  source  {source_covering} : {}  {}",
                link.source.label_display(),
                link.source.loc()
            );
            println!(
                "  target  {target_route} : {}  {}",
                link.target.label_display(),
                link.target.loc()
            );
            if link.rationale.is_empty() {
                println!("  rationale  -");
            } else {
                println!("  rationale");
                for line in link.rationale.split('\n') {
                    println!("    {line}");
                }
            }
        }
    }
}

fn print_snapshot_content(
    repo: &Repo,
    snapshot: &Snapshot,
    handle: &str,
    format: ContentFormat,
    source_context: Option<&mut SourceContext>,
) -> io::Result<()> {
    let content = segment::read_object(&repo.objects_dir(), &snapshot.hash).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "frozen content for {} ({}) is unavailable: {error}",
                snapshot.display_handle(),
                snapshot.hash
            ),
        )
    })?;
    let range = ContentRange {
        first_line: snapshot.a,
        first_col: snapshot.a_col,
        last_line: snapshot.b,
        last_col: snapshot.b_col,
    };
    let source_widths = if format == ContentFormat::Numbered {
        source_context
            .and_then(|context| context.matching_widths(repo, &snapshot.file, range, &content))
    } else {
        None
    };
    let mut out = io::stdout().lock();
    content::write_content_block(
        &mut out,
        Some(handle),
        &content,
        range,
        format,
        source_widths.as_deref(),
    )
}

fn print_task_content(
    repo: &Repo,
    iter: &Iter,
    task: &Task,
    format: ContentFormat,
    source_context: &mut SourceContext,
) -> io::Result<()> {
    match &task.body {
        TaskBody::Segment(snapshot) => print_snapshot_content(
            repo,
            snapshot,
            &snapshot.display_handle(),
            format,
            Some(source_context),
        ),
        TaskBody::Link(link) => {
            let IterSource::Connection {
                source_covering,
                target_covering,
                ..
            } = &iter.source
            else {
                unreachable!("link task in a covering iterator")
            };
            print_snapshot_content(
                repo,
                &link.source,
                &format!("source {source_covering}:{}", link.source.display_handle()),
                format,
                None,
            )?;
            print_snapshot_content(
                repo,
                &link.target,
                &format!("target {target_covering}:{}", link.target.display_handle()),
                format,
                None,
            )
        }
    }
}

fn cmd_iter_new(name: &str, args: &[String]) -> io::Result<u8> {
    if args.first().is_some_and(|arg| arg == "connection") {
        cmd_iter_new_connection(name, &args[1..])
    } else {
        cmd_iter_new_covering(name, args)
    }
}

fn ensure_new_iterator_path(repo: &Repo, name: &str) -> io::Result<()> {
    if repo.iterators_dir().join(name).exists() {
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("iterator '{name}' already exists (rm it first to re-freeze)"),
        ))
    } else {
        Ok(())
    }
}

fn cmd_iter_new_covering(name: &str, args: &[String]) -> io::Result<u8> {
    let mut covering: Option<String> = None;
    let mut order = Order::File;
    let mut label: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--order" => {
                let v = args.get(i + 1).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--order needs a value")
                })?;
                order = Order::parse(v)?;
                i += 2;
            }
            "--label" => {
                let v = args.get(i + 1).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--label needs a value")
                })?;
                label = Some(v.clone());
                i += 2;
            }
            other if other.starts_with('-') => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("iter new: unexpected flag '{other}'"),
                ));
            }
            other => {
                if covering.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "iter new accepts a single covering name",
                    ));
                }
                covering = Some(other.to_string());
                i += 1;
            }
        }
    }
    let covering = covering.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "iter <name> new <covering> [--order file|label] [--label <l>]",
        )
    })?;
    let repo = current_repo()?;
    ensure_new_iterator_path(&repo, name)?;
    let cov = resolve_covering(&repo, &covering)?;
    let selected: Vec<&CoveringEntry> = cov
        .entries
        .iter()
        .filter(|entry| {
            label
                .as_deref()
                .map(|value| entry.label == value)
                .unwrap_or(true)
        })
        .collect();
    cache::ensure_recorded_entries(&repo, &selected)?;
    let tasks = iterator::freeze(&cov, order, label.as_deref());
    if tasks.is_empty() {
        eprintln!(
            "(warning: iterator '{name}' froze 0 tasks{})",
            match &label {
                Some(l) => format!(" — no segment labelled '{l}' in covering '{}'", cov.name),
                None => String::new(),
            }
        );
    }
    let it = Iter {
        name: name.to_string(),
        source: IterSource::Covering {
            covering: cov.name.clone(),
            label: label.clone(),
            order,
        },
        cursor: None,
        tasks,
    };
    it.write(&repo)?;
    let (_, _, _, total) = it.counts();
    println!(
        "froze covering '{}' into iterator '{}': {} task(s), order={}{}",
        cov.name,
        name,
        total,
        order.as_str(),
        match &label {
            Some(l) => format!(", label={l}"),
            None => String::new(),
        }
    );
    Ok(0)
}

fn cmd_iter_new_connection(name: &str, args: &[String]) -> io::Result<u8> {
    let mut connection_name = None;
    let mut order = ConnectionOrder::Source;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--order" => {
                let value = args.get(index + 1).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--order needs a value")
                })?;
                order = ConnectionOrder::parse(value)?;
                index += 2;
            }
            "--label" => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "connection iterators do not accept --label",
                ));
            }
            other if other.starts_with('-') => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("iter new connection: unexpected flag '{other}'"),
                ));
            }
            other => {
                if connection_name.replace(other.to_string()).is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "iter new connection accepts one connection name",
                    ));
                }
                index += 1;
            }
        }
    }
    let connection_name = connection_name.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "iter <name> new connection <K> [--order source|target]",
        )
    })?;
    let repo = current_repo()?;
    ensure_new_iterator_path(&repo, name)?;
    let connection = Connection::read(&repo, &connection_name)?;
    let source_covering = Covering::read(&repo, &connection.source_covering)?;
    let target_repo = resolve_target_repo(&repo, &connection)?;
    let target_covering = Covering::read(&target_repo, &connection.target_covering)?;
    let tasks =
        iterator::freeze_connection(&connection, &source_covering, &target_covering, order)?;

    let mut source_entries = Vec::with_capacity(connection.links.len());
    let mut target_entries = Vec::with_capacity(connection.links.len());
    for link in &connection.links {
        let source_index = covering::endpoint_to_index(&source_covering, &link.a)
            .expect("freeze_connection resolved every source endpoint");
        let target_index = covering::endpoint_to_index(&target_covering, &link.b)
            .expect("freeze_connection resolved every target endpoint");
        source_entries.push(&source_covering.entries[source_index]);
        target_entries.push(&target_covering.entries[target_index]);
    }
    cache::ensure_recorded_entries(&repo, &source_entries)?;
    if target_repo.root == repo.root {
        cache::ensure_recorded_entries(&repo, &target_entries)?;
    } else {
        let mut copied_hashes = std::collections::BTreeSet::new();
        for entry in target_entries {
            if !copied_hashes.insert(entry.hash.clone()) {
                continue;
            }
            let content = cache::read_recorded_content(&target_repo, entry)?;
            let segment = Segment {
                file: entry.file.clone(),
                a: entry.a,
                b: entry.b,
                label: entry.label.clone(),
                content,
            };
            let written = segment::write_object(&repo.objects_dir(), &segment)?;
            if written != entry.hash {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "copied target object hash changed for {}: expected {}, got {}",
                        entry.loc(),
                        entry.hash,
                        written
                    ),
                ));
            }
        }
    }

    if tasks.is_empty() {
        eprintln!("(warning: iterator '{name}' froze 0 links from '{connection_name}')");
    }
    let iter = Iter {
        name: name.to_string(),
        source: IterSource::Connection {
            connection: connection.name.clone(),
            source_covering: connection.source_covering.clone(),
            target_peer: connection.target_peer.clone(),
            target_covering: connection.target_covering.clone(),
            order,
        },
        cursor: None,
        tasks,
    };
    iter.write(&repo)?;
    println!(
        "froze connection '{}' into iterator '{}': {} link task(s), order={}",
        connection.name,
        name,
        iter.tasks.len(),
        order.as_str()
    );
    Ok(0)
}

/// Parse the optional content override accepted by `next` and `current`.
/// `None` means use the verb's default; `Some(ContentFormat::None)` is an
/// explicit `--no-content`.
fn parse_content_flag(verb: &str, args: &[String]) -> io::Result<Option<ContentFormat>> {
    let mut format = None;
    for a in args {
        match a.as_str() {
            "--content" => {
                set_iter_content_format(verb, &mut format, ContentFormat::Numbered, "--content")?
            }
            "--content-plain" => {
                set_iter_content_format(verb, &mut format, ContentFormat::Plain, "--content-plain")?
            }
            "--no-content" => {
                set_iter_content_format(verb, &mut format, ContentFormat::None, "--no-content")?
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "iter {verb}: unexpected arg '{other}' \
                         (only --content, --content-plain, or --no-content is accepted)"
                    ),
                ));
            }
        }
    }
    Ok(format)
}

fn set_iter_content_format(
    verb: &str,
    current: &mut Option<ContentFormat>,
    requested: ContentFormat,
    flag: &str,
) -> io::Result<()> {
    if current.replace(requested).is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("iter {verb}: content format specified more than once (at '{flag}')"),
        ));
    }
    Ok(())
}

fn cmd_iter_next(name: &str, args: &[String]) -> io::Result<u8> {
    let content_format = parse_content_flag("next", args)?.unwrap_or(ContentFormat::Numbered);
    let repo = current_repo()?;
    let mut it = Iter::read(&repo, name)?;
    // Enumeration guarantee: refuse to advance off a still-pending task.
    if it.current_is_pending() {
        let cur = &it.tasks[it.cursor.unwrap()];
        eprintln!(
            "current task is still pending: {} — resolve it with `covmap iter {name} done` \
             or `covmap iter {name} skip` before advancing",
            cur.handle()
        );
        return Ok(1);
    }
    match it.first_pending() {
        Some(idx) => {
            it.cursor = Some(idx);
            it.write(&repo)?;
            print_task(&it.tasks[idx], &it);
            if content_format != ContentFormat::None {
                let mut source_context = SourceContext::default();
                print_task_content(
                    &repo,
                    &it,
                    &it.tasks[idx],
                    content_format,
                    &mut source_context,
                )?;
            }
            Ok(0)
        }
        None => {
            // Exhausted: print nothing, exit non-zero so a shell loop stops.
            Ok(1)
        }
    }
}

fn cmd_iter_current(name: &str, args: &[String]) -> io::Result<u8> {
    let content_format = parse_content_flag("current", args)?.unwrap_or(ContentFormat::Numbered);
    let repo = current_repo()?;
    let it = Iter::read(&repo, name)?;
    match it.cursor {
        Some(idx) => {
            print_task(&it.tasks[idx], &it);
            if content_format != ContentFormat::None {
                let mut source_context = SourceContext::default();
                print_task_content(
                    &repo,
                    &it,
                    &it.tasks[idx],
                    content_format,
                    &mut source_context,
                )?;
            }
            Ok(0)
        }
        None => {
            eprintln!("(cursor unset — run `covmap iter {name} next` to start)");
            Ok(1)
        }
    }
}

fn cmd_iter_resolve(name: &str, args: &[String], state: TaskState) -> io::Result<u8> {
    let note = parse_message_input(args)?.into_option();
    let repo = current_repo()?;
    let mut it = Iter::read(&repo, name)?;
    // A resolution replaces the note, so re-resolving without -m clears a
    // stale one (e.g. `done -m "verified"` then `skip` leaves no note).
    let idx = it.resolve_current(state, note)?;
    it.write(&repo)?;
    let verb = match state {
        TaskState::Done => "done",
        TaskState::Skipped => "skipped",
        TaskState::Pending => "pending",
    };
    println!("{}\t{verb}", it.tasks[idx].handle());
    Ok(0)
}

fn cmd_iter_choose(name: &str, args: &[String]) -> io::Result<u8> {
    let repo = current_repo()?;
    let mut it = Iter::read(&repo, name)?;
    let idx = it.resolve_task(args)?;
    it.cursor = Some(idx);
    it.write(&repo)?;
    print_task(&it.tasks[idx], &it);
    Ok(0)
}

fn cmd_iter_rewind(name: &str, args: &[String]) -> io::Result<u8> {
    let repo = current_repo()?;
    let mut it = Iter::read(&repo, name)?;
    let idx = if args.is_empty() {
        it.cursor.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "iter <name> rewind — no cursor set, pass a task address",
            )
        })?
    } else {
        it.resolve_task(args)?
    };
    if it.tasks[idx].state == TaskState::Pending {
        println!("{}\t(already pending)", it.tasks[idx].handle());
        return Ok(0);
    }
    it.tasks[idx].state = TaskState::Pending;
    it.tasks[idx].note.clear();
    it.write(&repo)?;
    println!("{}\trewound to pending", it.tasks[idx].handle());
    Ok(0)
}

fn cmd_iter_peek(name: &str, args: &[String]) -> io::Result<u8> {
    let mut all = false;
    let mut content_override = None;
    for a in args {
        match a.as_str() {
            "--all" => {
                if all {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "iter peek: --all specified more than once",
                    ));
                }
                all = true;
            }
            "--content" => set_iter_content_format(
                "peek",
                &mut content_override,
                ContentFormat::Numbered,
                "--content",
            )?,
            "--content-plain" => set_iter_content_format(
                "peek",
                &mut content_override,
                ContentFormat::Plain,
                "--content-plain",
            )?,
            "--no-content" => set_iter_content_format(
                "peek",
                &mut content_override,
                ContentFormat::None,
                "--no-content",
            )?,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("iter peek: unexpected arg '{other}'"),
                ));
            }
        }
    }
    let content_format = content_override.unwrap_or(ContentFormat::None);
    let repo = current_repo()?;
    let it = Iter::read(&repo, name)?;
    let mut source_context = SourceContext::default();
    if all {
        // The whole worklist in frozen order, each line tagged with its
        // state (and note) — an audit view including done/skipped tasks.
        for t in &it.tasks {
            println!("{}", t.print_line_stateful());
            if content_format != ContentFormat::None {
                print_task_content(&repo, &it, t, content_format, &mut source_context)?;
            }
        }
        return Ok(0);
    }
    // Default: every *pending* task, in frozen order — the set you can
    // `choose` among (includes the active one). This is a look-ahead, so it
    // does not move the cursor.
    let pending = it.pending_indices();
    if pending.is_empty() {
        eprintln!("(no pending tasks remain)");
        return Ok(1);
    }
    for &idx in &pending {
        println!("{}", it.tasks[idx].print_line());
        if content_format != ContentFormat::None {
            print_task_content(
                &repo,
                &it,
                &it.tasks[idx],
                content_format,
                &mut source_context,
            )?;
        }
    }
    Ok(0)
}

fn cmd_iter_status(name: &str) -> io::Result<u8> {
    let repo = current_repo()?;
    let it = Iter::read(&repo, name)?;
    println!("{}", it.summary());
    Ok(0)
}

fn cmd_iter_finished(name: &str) -> io::Result<u8> {
    let repo = current_repo()?;
    let it = Iter::read(&repo, name)?;
    Ok(if it.is_finished() { 0 } else { 1 })
}

fn rm_iterator(args: &[String]) -> io::Result<u8> {
    let name = one_arg(args, "rm iterator <I>")?;
    let repo = current_repo()?;
    let path = repo.iterators_dir().join(name);
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("iterator '{name}' not found"),
        ));
    }
    fs::remove_file(&path)?;
    println!("removed iterator '{name}' (source untouched)");
    Ok(0)
}

/// Reject any argument to a verb that takes none. This makes a stray token
/// fail loudly instead of being silently ignored — notably a `#` comment
/// pasted into an interactive zsh, where `#` is not a comment and arrives
/// as an argument (which otherwise leaves the task unresolved and a
/// `while ! finished` loop spinning).
fn no_args(verb: &str, args: &[String]) -> io::Result<()> {
    match args.first() {
        None => Ok(()),
        Some(a) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("iter {verb} takes no arguments (got '{a}')"),
        )),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum MessageInput {
    Absent,
    Explicit(String),
}

impl MessageInput {
    fn into_option(self) -> Option<String> {
        match self {
            MessageInput::Absent => None,
            MessageInput::Explicit(value) => Some(value),
        }
    }
}

/// Parse and normalize repeated `-m <msg>` / `--message <msg>` arguments.
/// Any other argument is an error.
fn parse_message_input(args: &[String]) -> io::Result<MessageInput> {
    let mut messages = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-m" | "--message" => {
                let v = args.get(i + 1).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "-m needs a message")
                })?;
                messages.push(v.clone());
                i += 2;
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unexpected argument '{other}' (only -m <msg> is accepted)"),
                ));
            }
        }
    }
    if messages.is_empty() {
        Ok(MessageInput::Absent)
    } else {
        Ok(MessageInput::Explicit(crate::message::normalize_values(
            &messages,
        )))
    }
}

// ---- html -----------------------------------------------------------------

fn cmd_html(args: &[String]) -> io::Result<u8> {
    let mut out_path: Option<String> = None;
    let mut covering: Option<String> = None;
    let mut connection: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                out_path = Some(args.get(i + 1).cloned().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "-o needs a path")
                })?);
                i += 2;
            }
            "--covering" => {
                covering = Some(args.get(i + 1).cloned().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--covering needs a name")
                })?);
                i += 2;
            }
            "--connection" => {
                connection = Some(args.get(i + 1).cloned().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--connection needs a name")
                })?);
                i += 2;
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("html: unexpected arg '{other}'"),
                ));
            }
        }
    }
    let repo = current_repo()?;
    let path = match out_path {
        Some(p) => PathBuf::from(p),
        None => repo.dot().join("report.html"),
    };
    // Explicit covering selection is standalone. Auto-select a connection only
    // when neither selector was supplied; multiple connections are ambiguous.
    if covering.is_none() && connection.is_none() {
        let all = crate::connection::Connection::list(&repo)?;
        match all.len() {
            0 => {}
            1 => connection = Some(all.into_iter().next().unwrap()),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "html: {} connections exist; pass --connection <K> to choose one, or --covering <C> for a standalone report:\n  {}",
                        all.len(),
                        all.join("\n  ")
                    ),
                ));
            }
        }
    }
    // Validate and render before creating or replacing the output file.
    let html = crate::html::render(&repo, covering.as_deref(), connection.as_deref())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, html)?;
    println!("wrote {}", path.display());
    Ok(0)
}

// ---- plumbing -------------------------------------------------------------

fn cmd_hash_segment(args: &[String]) -> io::Result<u8> {
    if args.len() < 3 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "hash-segment <file> <a> <b> [-w]",
        ));
    }
    let file = &args[0];
    let (a, a_col) = parse_line_col(&args[1])?;
    let (b, b_col) = parse_line_col(&args[2])?;
    // The hash is content only, so hash-segment takes no label; a stray
    // non-flag argument is a mistake (likely an old-style label).
    let mut write = false;
    for a in &args[3..] {
        if a == "-w" {
            write = true;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("hash-segment: unexpected argument '{a}' (labels are not hashed; the hash is content only)"),
            ));
        }
    }
    let raw = fs::read_to_string(file)?;
    let lines: Vec<String> = raw.split_inclusive('\n').map(|s| s.to_string()).collect();
    let content = segment::extract_content(&lines, a, a_col, b, b_col).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "range {}..{} out of bounds for {file} ({} lines)",
                args[1],
                args[2],
                lines.len()
            ),
        )
    })?;
    let seg = Segment {
        file: file.to_string(),
        a,
        b,
        label: String::new(),
        content,
    };
    let h = seg.hash();
    println!("{h}");
    if write {
        let repo = current_repo()?;
        segment::write_object(&repo.objects_dir(), &seg)?;
    }
    Ok(0)
}

fn cmd_cat_segment(args: &[String]) -> io::Result<u8> {
    let prefix = args
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "cat-segment <hash>"))?;
    let repo = current_repo()?;
    let resolved = cache::resolve_local_hash(&repo, prefix)?;
    let content = cache::read_resolved_content(&repo, &resolved)?;
    let mut out = io::stdout().lock();
    out.write_all(content.as_bytes())?;
    Ok(0)
}

fn cmd_ls_segments(args: &[String]) -> io::Result<u8> {
    let mut long = false;
    let mut name: Option<String> = None;
    for a in args {
        match a.as_str() {
            "-l" => long = true,
            other => name = Some(other.to_string()),
        }
    }
    let repo = current_repo()?;
    let c = resolve_covering(&repo, &name.unwrap_or_else(|| "HEAD".to_string()))?;
    for e in &c.entries {
        if long {
            // Full per-segment record, TAB-delimited, empty fields for
            // absent name/message — the machine substrate `ls -l` renders.
            // Columns: hash file a b label name message(first line).
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                e.hash,
                e.file,
                e.a,
                e.b,
                e.label,
                e.name.as_deref().unwrap_or(""),
                e.message
                    .as_deref()
                    .map(|m| m.split('\n').next().unwrap_or(""))
                    .unwrap_or("")
            );
        } else {
            println!("{}", e.hash);
        }
    }
    Ok(0)
}

fn cmd_ls_links(args: &[String]) -> io::Result<u8> {
    let mut resolve = false;
    let mut name: Option<String> = None;
    for a in args {
        match a.as_str() {
            "--resolve" => resolve = true,
            other => name = Some(other.to_string()),
        }
    }
    let n = name.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "ls-links [--resolve] <connection>",
        )
    })?;
    let repo = current_repo()?;
    let k = Connection::read(&repo, &n)?;
    if resolve {
        // Resolved form: a-label a-loc b-label b-loc note (TAB), so a
        // consumer never has to join by hand. Endpoints that no longer
        // resolve emit empty label/loc fields.
        let src = Covering::read(&repo, &k.source_covering)?;
        let tgt = resolve_target_repo(&repo, &k)
            .ok()
            .and_then(|target| Covering::read(&target, &k.target_covering).ok());
        if tgt.is_none() && k.target_peer != peer::SELF {
            eprintln!(
                "warning: peer '{}' is unavailable; target fields are empty",
                k.target_peer
            );
        }
        for p in &k.links {
            let (al, aloc) = resolve_fields(Some(&src), &p.a);
            let (bl, bloc) = resolve_fields(tgt.as_ref(), &p.b);
            println!(
                "{}\t{}\t{}\t{}\t{}",
                al,
                aloc,
                bl,
                bloc,
                crate::message::escape_field(&p.note)
            );
        }
    } else {
        for p in &k.links {
            if p.note.is_empty() {
                println!("{}\t{}", p.a, p.b);
            } else {
                println!(
                    "{}\t{}\t{}",
                    p.a,
                    p.b,
                    crate::message::escape_field(&p.note)
                );
            }
        }
    }
    Ok(0)
}

/// (label, loc) for an endpoint, or empty strings when it does not resolve.
fn resolve_fields(c: Option<&Covering>, ep: &str) -> (String, String) {
    // Keep the named occurrence: a hash round-trip can select a different entry.
    c.and_then(|c| covering::endpoint_to_index(c, ep).map(|index| &c.entries[index]))
        .map(|entry| (entry.label.clone(), entry.loc()))
        .unwrap_or_default()
}

fn cmd_rev_parse(args: &[String]) -> io::Result<u8> {
    let addr = args
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "rev-parse <addr>"))?;
    let repo = current_repo()?;
    let (covering, prefix) = parse_addr(addr);
    let full = match covering {
        Some(cn) => {
            let c = resolve_covering(&repo, &cn)?;
            covering::resolve_segment_hash(&c, &prefix)?
        }
        None => cache::resolve_local_hash(&repo, &prefix)?.hash,
    };
    println!("{full}");
    Ok(0)
}

fn cmd_fsck(args: &[String]) -> io::Result<u8> {
    let mut broken_only = false;
    let mut offline = false;
    let mut hydrate = false;
    for a in args {
        match a.as_str() {
            "--broken-links" => broken_only = true,
            "--offline" => offline = true,
            "--hydrate" => hydrate = true,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("fsck: unexpected argument '{other}'"),
                ))
            }
        }
    }
    if hydrate && !offline {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "fsck --hydrate requires --offline",
        ));
    }
    if hydrate && broken_only {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "fsck --hydrate cannot be combined with --broken-links",
        ));
    }

    let repo = current_repo()?;
    let mut errs = 0usize;
    if let Err(error) = repo.read_head() {
        eprintln!("fsck: HEAD: {error}");
        errs += 1;
    }
    for issue in walk::layout_issues(&repo) {
        eprintln!("fsck: selection policy: {issue}");
        errs += 1;
    }
    let bindings = peer::read_bindings(&repo)?;
    for issue in &bindings.issues {
        eprintln!("fsck: peer bindings: {issue}");
        errs += 1;
    }
    if let Some((old, new)) = peer::read_rename_journal(&repo)? {
        eprintln!(
            "fsck: unfinished peer rename {old} -> {new}; \
             run `covmap peer rename {old} {new}` to resume"
        );
        errs += 1;
    }
    for name in Iter::list(&repo)? {
        if let Err(error) = Iter::read(&repo, &name) {
            eprintln!("fsck: iterator {name}: {error}");
            errs += 1;
        }
    }
    if !broken_only {
        for cn in Covering::list(&repo)? {
            let c = Covering::read(&repo, &cn)?;
            for issue in covering::partition_issues(&c) {
                eprintln!("fsck: covering {cn} {issue}");
                errs += 1;
            }

            let mut by_file: BTreeMap<&str, Vec<&CoveringEntry>> = BTreeMap::new();
            for entry in &c.entries {
                by_file.entry(entry.file.as_str()).or_default().push(entry);
            }
            for (file, entries) in by_file {
                let lines = match cache::source_lines(&repo, file) {
                    Ok(lines) => Some(lines),
                    Err(error) => {
                        eprintln!("fsck: covering {cn}: {error}");
                        errs += 1;
                        None
                    }
                };
                for entry in entries {
                    let object = segment::read_object(&repo.objects_dir(), &entry.hash);
                    let missing =
                        matches!(&object, Err(error) if error.kind() == io::ErrorKind::NotFound);

                    if let Some(lines) = &lines {
                        let source_result = if hydrate && missing {
                            cache::hydrate_entry_from_lines(&repo, entry, lines).map(|_| ())
                        } else {
                            cache::source_content_from_lines(lines, entry).map(|_| ())
                        };
                        if let Err(error) = source_result {
                            if hydrate && missing {
                                eprintln!(
                                    "fsck: covering {cn} {}: cannot hydrate: {error}",
                                    entry.loc()
                                );
                            } else {
                                eprintln!("fsck: covering {cn} {}: {error}", entry.loc());
                            }
                            errs += 1;
                        }
                    }

                    match object {
                        Ok(_) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => {
                            eprintln!("fsck: covering {cn} {}: {error}", entry.loc());
                            errs += 1;
                        }
                    }
                }
            }
        }
    }

    let mut unchecked = 0usize;
    for kn in Connection::list(&repo)? {
        let k = Connection::read(&repo, &kn)?;
        let src = Covering::read(&repo, &k.source_covering)?;
        if k.target_peer != peer::SELF {
            if let Ok(target) = peer::resolve(&repo, &k.target_peer) {
                if target.root == repo.root {
                    eprintln!(
                        "fsck: connection {kn} uses noncanonical self peer '{}'; \
                         run `covmap peer rename {} .`",
                        k.target_peer, k.target_peer
                    );
                    errs += 1;
                }
            }
        }
        if offline && k.target_peer != peer::SELF {
            for link in &k.links {
                if !covering::endpoint_resolves(&src, &link.a) {
                    println!("{}\t{}\t{}", kn, link.a, link.b);
                    errs += 1;
                }
            }
            eprintln!(
                "fsck: connection {kn} target unchecked in --offline mode: {}:{}",
                k.target_peer, k.target_covering
            );
            unchecked += 1;
            continue;
        }
        let tgt_repo = resolve_target_repo(&repo, &k)?;
        let tgt = Covering::read(&tgt_repo, &k.target_covering)?;
        for p in &k.links {
            let a_ok = covering::endpoint_resolves(&src, &p.a);
            let b_ok = covering::endpoint_resolves(&tgt, &p.b);
            if !a_ok || !b_ok {
                println!("{}\t{}\t{}", kn, p.a, p.b);
                errs += 1;
            }
        }
    }
    if !broken_only {
        if errs == 0 {
            if unchecked == 0 {
                println!("fsck: ok");
            } else {
                println!("fsck: ok ({unchecked} external connection(s) unchecked)");
            }
        } else {
            eprintln!("fsck: {errs} issue(s)");
        }
    }
    Ok(if errs > 0 { 1 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_repo(tag: &str) -> Repo {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("covmap-cli-{tag}-{}-{nonce}", std::process::id()));
        fs::create_dir_all(root.join(".covmap")).unwrap();
        Repo { root }
    }

    fn named_entry(hash: &str, line: usize, name: &str) -> CoveringEntry {
        CoveringEntry {
            hash: hash.to_string(),
            file: "file.txt".to_string(),
            a: line,
            a_col: None,
            b: line,
            b_col: None,
            label: "mapped".to_string(),
            name: Some(name.to_string()),
            message: None,
        }
    }

    fn split_entry(hash: &str, file: &str, end_line: usize, name: &str) -> CoveringEntry {
        CoveringEntry {
            hash: hash.to_string(),
            file: file.to_string(),
            a: 1,
            a_col: None,
            b: end_line,
            b_col: None,
            label: "unknown".to_string(),
            name: Some(name.to_string()),
            message: None,
        }
    }

    fn initialize_test_repo(repo: &Repo) {
        fs::create_dir_all(repo.objects_dir()).unwrap();
        fs::create_dir_all(repo.coverings_dir()).unwrap();
        fs::create_dir_all(repo.connections_dir()).unwrap();
        fs::write(repo.head_file(), "main\n").unwrap();
    }

    #[test]
    fn resolved_link_fields_preserve_named_occurrences_and_missing_endpoint_behavior() {
        let hash = "1111111111111111";
        let mut first = named_entry(hash, 1, "first");
        first.label = "first-label".to_string();
        let mut second = named_entry(hash, 2, "second");
        second.label = "second-label".to_string();
        let mut unlabelled = named_entry("2222222222222222", 3, "unlabelled");
        unlabelled.label.clear();
        let covering = Covering {
            name: "main".to_string(),
            entries: vec![first, second, unlabelled],
        };

        for (endpoint, label, location) in [
            ("@first", "first-label", "file.txt:1..1"),
            ("@second", "second-label", "file.txt:2..2"),
            // Bare hashes retain the existing first-occurrence behavior.
            (hash, "first-label", "file.txt:1..1"),
            ("@unlabelled", "", "file.txt:3..3"),
            ("@missing", "", ""),
            ("3333333333333333", "", ""),
        ] {
            assert_eq!(
                resolve_fields(Some(&covering), endpoint),
                (label.to_string(), location.to_string()),
                "endpoint {endpoint}"
            );
        }
        assert_eq!(
            resolve_fields(None, "@second"),
            (String::new(), String::new())
        );
    }

    #[test]
    fn iterator_content_overrides_distinguish_default_from_no_content() {
        assert_eq!(parse_content_flag("next", &[]).unwrap(), None);
        assert_eq!(
            parse_content_flag("next", &["--no-content".to_string()]).unwrap(),
            Some(ContentFormat::None)
        );
        assert_eq!(
            parse_content_flag("current", &["--content-plain".to_string()]).unwrap(),
            Some(ContentFormat::Plain)
        );
        let conflict = ["--no-content", "--content"].map(String::from).to_vec();
        assert!(parse_content_flag("next", &conflict)
            .unwrap_err()
            .to_string()
            .contains("content format specified more than once"));
    }

    #[test]
    fn connection_iterator_dispatch_reports_a_missing_connection_name() {
        for args in [
            vec!["connection".to_string()],
            ["connection", "--order", "source"]
                .map(String::from)
                .to_vec(),
        ] {
            let error = cmd_iter_new("review", &args).unwrap_err().to_string();
            assert!(error.contains("new connection <K>"), "{error}");
        }
    }

    #[test]
    fn remap_scope_accepts_a_bare_covering_name() {
        let repo = temp_repo("remap-covering");
        initialize_test_repo(&repo);
        Covering {
            name: "theory".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();

        assert_eq!(
            remap_scope(&repo, Some("theory")).unwrap(),
            ("theory".to_string(), None)
        );
        assert_eq!(
            remap_scope(&repo, Some("HEAD")).unwrap(),
            ("HEAD".to_string(), None)
        );
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn remap_scope_accepts_named_hashed_and_positional_segment_addresses() {
        let repo = temp_repo("remap-segment");
        initialize_test_repo(&repo);
        Covering {
            name: "main".into(),
            entries: vec![split_entry("1234567890abcdef", "other.txt", 2, "other")],
        }
        .write(&repo)
        .unwrap();

        let expected = ("main".to_string(), Some("other.txt".to_string()));
        assert_eq!(remap_scope(&repo, Some("main:@other")).unwrap(), expected);
        assert_eq!(remap_scope(&repo, Some("main:1234")).unwrap(), expected);
        assert_eq!(
            remap_scope(&repo, Some("main:other.txt:2")).unwrap(),
            expected
        );
        assert_eq!(
            remap_scope(&repo, Some("@other")).unwrap(),
            ("HEAD".to_string(), Some("other.txt".to_string()))
        );
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn split_selector_prefers_exact_files_and_accepts_all_segment_forms() {
        let repo = temp_repo("split-selector");
        initialize_test_repo(&repo);
        let covering = Covering {
            name: "main".into(),
            entries: vec![
                split_entry("abcdef0123456789", "ab", 1, "hex-file"),
                split_entry("1234567890abcdef", "other.txt", 2, "other"),
            ],
        };
        covering.write(&repo).unwrap();

        let (_, file) = resolve_split_selector(&repo, "ab").unwrap();
        assert!(matches!(file, covering::SplitScope::File(ref f) if f == "ab"));
        let (_, named) = resolve_split_selector(&repo, "main:@other").unwrap();
        assert!(matches!(named, covering::SplitScope::Segment(1)));
        let (_, positioned) = resolve_split_selector(&repo, "other.txt:2").unwrap();
        assert!(matches!(positioned, covering::SplitScope::Segment(1)));
        let (_, hashed) = resolve_split_selector(&repo, "main:1234").unwrap();
        assert!(matches!(hashed, covering::SplitScope::Segment(1)));

        let malformed = resolve_split_selector(&repo, "main:other.txt:nope").unwrap_err();
        assert!(malformed.to_string().contains("not a valid file:line"));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn split_impact_discovery_covers_name_hash_source_and_target() {
        let repo = temp_repo("split-impacts");
        initialize_test_repo(&repo);
        let content = "a\nb\n";
        let segment = Segment {
            file: "file.txt".into(),
            a: 1,
            b: 2,
            label: "mapped".into(),
            content: content.into(),
        };
        let hash = segment::write_object(&repo.objects_dir(), &segment).unwrap();
        let covering = Covering {
            name: "main".into(),
            entries: vec![split_entry(&hash, "file.txt", 2, "whole")],
        };
        covering.write(&repo).unwrap();
        Connection {
            name: "self".into(),
            source_covering: "main".into(),
            target_peer: ".".to_string(),
            target_covering: "main".into(),
            links: vec![
                Link {
                    a: "@whole".into(),
                    b: "@whole".into(),
                    note: String::new(),
                },
                Link {
                    a: hash.clone(),
                    b: "@whole".into(),
                    note: String::new(),
                },
            ],
        }
        .write(&repo)
        .unwrap();
        let plan = covering::plan_split_many(
            &repo,
            &covering,
            covering::SplitScope::Segment(0),
            &[covering::Pos { line: 2, col: None }],
        )
        .unwrap();

        let warnings = discover_split_warnings(&repo, &covering, &plan).unwrap();

        assert_eq!(warnings.len(), 3);
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning.contains("name endpoint"))
                .count(),
            2
        );
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning.contains("hash endpoint"))
                .count(),
            1
        );
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("source hash endpoint")));
        assert!(warnings.iter().any(
            |warning| warning.contains("target name endpoint") && warning.ends_with("to 1..1")
        ));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn shell_quote_round_trips_without_evaluating_note_syntax() {
        let value = "spaces ' \"$HOME\" `printf executed` $(printf executed) ; * ? !";
        let script = format!("printf '%s' {}", posix_shell_quote(value));
        let output = Command::new("sh").args(["-c", &script]).output().unwrap();

        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), value);
    }

    #[test]
    fn link_messages_repairs_and_removal_diagnostics_are_canonical() {
        let short = ["map", "@source", "@target", "-m", "why"]
            .map(String::from)
            .to_vec();
        let long = ["map", "@source", "@target", "--message", "why"]
            .map(String::from)
            .to_vec();
        let positional = ["map", "@source", "@target", "why"]
            .map(String::from)
            .to_vec();
        let repeated = ["map", "@source", "@target", "-m", "one", "-m", "two"]
            .map(String::from)
            .to_vec();

        assert_eq!(parse_link_args(&short).unwrap().3.as_deref(), Some("why"));
        assert_eq!(parse_link_args(&long).unwrap().3.as_deref(), Some("why"));
        assert!(parse_link_args(&positional)
            .unwrap_err()
            .to_string()
            .contains("only -m <msg> is accepted"));
        assert_eq!(
            parse_link_args(&repeated).unwrap().3.as_deref(),
            Some("one\n\ntwo")
        );
        assert_eq!(
            link_command("map", "@source", "@target", "why"),
            "covmap link 'map' '@source' '@target' -m 'why'"
        );
        assert_eq!(
            link_command("map", "@source", "@target", ""),
            "covmap link 'map' '@source' '@target'"
        );
        assert_eq!(
            rm_link_command("map", "@source", "@target"),
            "covmap rm link 'map' '@source' '@target'"
        );
        let short_link = cmd_rm(&["link".into(), "map".into()])
            .unwrap_err()
            .to_string();
        assert!(short_link.contains("rm link <K> <A> <B>"));
        assert!(short_link.contains("covmap rm connection 'map'"));
        let unknown = cmd_rm(&["draft".into()]).unwrap_err().to_string();
        assert!(unknown.contains("unknown kind 'draft'"));
        assert!(unknown.contains(RM_KINDS));
    }

    #[test]
    fn shared_message_parser_normalizes_repeated_values() {
        let repeated = ["-m", "first", "--message", "second"]
            .map(String::from)
            .to_vec();
        let single = ["--message", "only"].map(String::from).to_vec();

        assert_eq!(
            parse_message_input(&repeated).unwrap(),
            MessageInput::Explicit("first\n\nsecond".to_string())
        );
        assert_eq!(
            parse_message_input(&single).unwrap(),
            MessageInput::Explicit("only".to_string())
        );
        assert_eq!(parse_message_input(&[]).unwrap(), MessageInput::Absent);
    }

    #[test]
    fn covering_removal_reports_only_connection_dependencies() {
        let repo = temp_repo("rm-connection-dependencies");
        initialize_test_repo(&repo);
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        Covering {
            name: "other".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        Connection {
            name: "a-source".to_string(),
            source_covering: "draft".to_string(),
            target_peer: peer::SELF.to_string(),
            target_covering: "other".to_string(),
            links: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        Connection {
            name: "b-target".to_string(),
            source_covering: "other".to_string(),
            target_peer: peer::SELF.to_string(),
            target_covering: "draft".to_string(),
            links: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        Connection {
            name: "c-both".to_string(),
            source_covering: "draft".to_string(),
            target_peer: peer::SELF.to_string(),
            target_covering: "draft".to_string(),
            links: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        // A remote target with the same covering name is not a dependency on
        // the local covering.
        Connection {
            name: "d-external".to_string(),
            source_covering: "other".to_string(),
            target_peer: "remote".to_string(),
            target_covering: "draft".to_string(),
            links: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        Iter {
            name: "review pass".to_string(),
            source: IterSource::Covering {
                covering: "draft".to_string(),
                label: None,
                order: Order::File,
            },
            cursor: None,
            tasks: Vec::new(),
        }
        .write(&repo)
        .unwrap();

        let error = remove_covering(&repo, "draft").unwrap_err();
        let message = error.to_string();

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(repo.coverings_dir().join("draft").exists());
        assert!(message.contains("connection 'a-source' (source)"));
        assert!(message.contains("connection 'b-target' (target)"));
        assert!(message.contains("connection 'c-both' (source and target)"));
        assert!(!message.contains("d-external"));
        assert!(!message.contains("review pass"));
        assert!(repo.iterators_dir().join("review pass").exists());
        assert!(
            message.find("a-source").unwrap() < message.find("b-target").unwrap()
                && message.find("b-target").unwrap() < message.find("c-both").unwrap()
        );
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_keeps_head_policy_objects_reports_and_other_refs() {
        let repo = temp_repo("rm-retained-state");
        initialize_test_repo(&repo);
        fs::write(repo.head_file(), "draft\n").unwrap();
        let object = repo.objects_dir().join("aa").join("retained");
        fs::create_dir_all(object.parent().unwrap()).unwrap();
        fs::write(&object, "content").unwrap();
        let policy = repo.selection_dir("draft").unwrap().join("include");
        fs::create_dir_all(policy.parent().unwrap()).unwrap();
        fs::write(&policy, "/file.txt\n").unwrap();
        let report = repo.dot().join("report.html");
        fs::write(&report, "report").unwrap();
        Covering {
            name: "draft".to_string(),
            entries: vec![named_entry("1111111111111111", 1, "item")],
        }
        .write(&repo)
        .unwrap();
        Covering {
            name: "other".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();

        let removed = remove_covering(&repo, "HEAD").unwrap();

        assert_eq!(removed.covering.name, "draft");
        assert_eq!(removed.covering.entries.len(), 1);
        assert!(removed.was_head);
        assert!(removed.had_selection_policy);
        assert!(removed.iterator_warnings.is_empty());
        assert!(!repo.coverings_dir().join("draft").exists());
        assert!(repo.coverings_dir().join("other").is_file());
        assert_eq!(repo.read_head().unwrap(), "draft");
        assert_eq!(fs::read_to_string(object).unwrap(), "content");
        assert_eq!(fs::read_to_string(policy).unwrap(), "/file.txt\n");
        assert_eq!(fs::read_to_string(report).unwrap(), "report");
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_by_explicit_name_marks_the_current_head_target() {
        let repo = temp_repo("rm-explicit-head-target");
        initialize_test_repo(&repo);
        fs::write(repo.head_file(), "draft\n").unwrap();
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();

        let removed = remove_covering(&repo, "draft").unwrap();

        assert!(removed.was_head);
        assert!(!repo.coverings_dir().join("draft").exists());
        assert_eq!(repo.read_head().unwrap(), "draft");
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_by_explicit_name_ignores_an_unreadable_head() {
        for (case, head_contents) in [
            ("missing", None),
            ("malformed", Some("not a valid covering name\n")),
        ] {
            let repo = temp_repo(&format!("rm-explicit-unreadable-head-{case}"));
            initialize_test_repo(&repo);
            match head_contents {
                Some(contents) => fs::write(repo.head_file(), contents).unwrap(),
                None => fs::remove_file(repo.head_file()).unwrap(),
            }
            Covering {
                name: "draft".to_string(),
                entries: Vec::new(),
            }
            .write(&repo)
            .unwrap();

            let removed = remove_covering(&repo, "draft").unwrap();

            assert!(!removed.was_head, "{case}");
            assert!(!repo.coverings_dir().join("draft").exists(), "{case}");
            fs::remove_dir_all(repo.root).unwrap();
        }
    }

    #[test]
    fn covering_removal_warns_for_a_surviving_iterator() {
        let repo = temp_repo("rm-iterator-warning");
        initialize_test_repo(&repo);
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        Iter {
            name: "review pass".to_string(),
            source: IterSource::Covering {
                covering: "draft".to_string(),
                label: None,
                order: Order::File,
            },
            cursor: None,
            tasks: Vec::new(),
        }
        .write(&repo)
        .unwrap();

        let removed = remove_covering(&repo, "draft").unwrap();

        assert!(!repo.coverings_dir().join("draft").exists());
        assert!(!removed.had_selection_policy);
        assert_eq!(removed.iterator_warnings.len(), 1);
        assert!(removed.iterator_warnings[0]
            .contains("iterator 'review pass' references covering 'draft'"));
        assert!(removed.iterator_warnings[0].contains("remains usable after removal"));
        assert!(removed.iterator_warnings[0].contains("covmap rm iterator 'review pass'"));
        assert!(matches!(
            Iter::read(&repo, "review pass").unwrap().source,
            IterSource::Covering { covering, .. } if covering == "draft"
        ));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_warns_but_proceeds_for_a_malformed_iterator() {
        let repo = temp_repo("rm-malformed-iterator");
        initialize_test_repo(&repo);
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        let malformed = repo.iterators_dir().join("broken");
        fs::create_dir_all(repo.iterators_dir()).unwrap();
        fs::write(&malformed, "malformed\n").unwrap();

        let removed = remove_covering(&repo, "draft").unwrap();

        assert!(!repo.coverings_dir().join("draft").exists());
        assert!(malformed.exists());
        assert_eq!(removed.iterator_warnings.len(), 1);
        assert!(removed.iterator_warnings[0].contains(&malformed.display().to_string()));
        assert!(removed.iterator_warnings[0].contains("iterator state is advisory"));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_warns_when_iterator_inventory_is_not_a_directory() {
        let repo = temp_repo("rm-iterator-inventory-file");
        initialize_test_repo(&repo);
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        fs::write(repo.iterators_dir(), "not-a-directory\n").unwrap();

        let removed = remove_covering(&repo, "draft").unwrap();

        assert!(!repo.coverings_dir().join("draft").exists());
        assert_eq!(removed.iterator_warnings.len(), 1);
        assert!(removed.iterator_warnings[0].contains(&repo.iterators_dir().display().to_string()));
        assert!(removed.iterator_warnings[0].contains("not a directory"));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_aborts_when_connection_inventory_is_malformed() {
        let repo = temp_repo("rm-malformed-connection");
        initialize_test_repo(&repo);
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        let malformed = repo.connections_dir().join("broken");
        fs::write(&malformed, "# source_covering=other\nmalformed\n").unwrap();

        let error = remove_covering(&repo, "draft").unwrap_err();
        let message = error.to_string();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(repo.coverings_dir().join("draft").exists());
        assert!(malformed.exists());
        assert!(message.contains(&malformed.display().to_string()));
        assert!(message.contains("blocked for every covering"));
        assert!(message.contains("`covmap rm connection` also refuses malformed refs"));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_aborts_when_connection_inventory_is_not_a_directory() {
        let repo = temp_repo("rm-connection-inventory-file");
        initialize_test_repo(&repo);
        Covering {
            name: "draft".to_string(),
            entries: Vec::new(),
        }
        .write(&repo)
        .unwrap();
        fs::remove_dir(repo.connections_dir()).unwrap();
        fs::write(repo.connections_dir(), "not-a-directory\n").unwrap();

        let error = remove_covering(&repo, "draft").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(repo.coverings_dir().join("draft").exists());
        assert!(error
            .to_string()
            .contains(&repo.connections_dir().display().to_string()));
        assert!(error.to_string().contains("not a directory"));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_removal_reports_a_missing_covering_cleanly() {
        let repo = temp_repo("rm-missing-covering");
        initialize_test_repo(&repo);

        let error = remove_covering(&repo, "absent").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(error.to_string(), "no such covering 'absent'");
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn rename_discovery_handles_source_target_and_both_sides() {
        let repo = temp_repo("rename-sides");
        let covering = Covering {
            name: "main".to_string(),
            entries: vec![
                named_entry("1111111111111111", 1, "old"),
                named_entry("2222222222222222", 2, "other"),
            ],
        };
        covering.write(&repo).unwrap();
        Connection {
            name: "self".to_string(),
            source_covering: "main".to_string(),
            target_peer: ".".to_string(),
            target_covering: "main".to_string(),
            links: vec![
                Link {
                    a: "@old".to_string(),
                    b: "@other".to_string(),
                    note: "source".to_string(),
                },
                Link {
                    a: "@other".to_string(),
                    b: "@old".to_string(),
                    note: "target".to_string(),
                },
                Link {
                    a: "@old".to_string(),
                    b: "@old".to_string(),
                    note: "both".to_string(),
                },
            ],
        }
        .write(&repo)
        .unwrap();

        let impacts = discover_name_impacts(&repo, &covering, "old", Some("new")).unwrap();

        assert_eq!(impacts.len(), 3);
        assert!(impacts
            .iter()
            .any(|impact| impact.side == NameImpactSide::Source));
        assert!(impacts
            .iter()
            .any(|impact| impact.side == NameImpactSide::Target));
        let both = impacts
            .iter()
            .find(|impact| impact.side == NameImpactSide::Both)
            .unwrap();
        assert!(matches!(
            &both.repair,
            NameRepair::Ready { a, b } if a == "@new" && b == "@new"
        ));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn rename_discovery_blocks_collisions_and_broken_far_endpoints() {
        let repo = temp_repo("rename-conflicts");
        let covering = Covering {
            name: "main".to_string(),
            entries: vec![
                named_entry("1111111111111111", 1, "old"),
                named_entry("2222222222222222", 2, "other"),
            ],
        };
        covering.write(&repo).unwrap();
        Connection {
            name: "self".to_string(),
            source_covering: "main".to_string(),
            target_peer: ".".to_string(),
            target_covering: "main".to_string(),
            links: vec![
                Link {
                    a: "@old".to_string(),
                    b: "@other".to_string(),
                    note: String::new(),
                },
                Link {
                    a: "@new".to_string(),
                    b: "@other".to_string(),
                    note: String::new(),
                },
                Link {
                    a: "@old".to_string(),
                    b: "@missing".to_string(),
                    note: String::new(),
                },
            ],
        }
        .write(&repo)
        .unwrap();

        let impacts = discover_name_impacts(&repo, &covering, "old", Some("new")).unwrap();

        assert_eq!(impacts.len(), 2);
        assert!(impacts.iter().any(|impact| impact.old_b == "@other"
            && matches!(impact.repair, NameRepair::Collision { .. })));
        assert!(impacts
            .iter()
            .any(|impact| impact.old_b == "@missing"
                && matches!(impact.repair, NameRepair::BrokenFar)));
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn rename_rendering_groups_fanout_into_one_executable_block() {
        let no_impacts = render_name_impacts(&[], "unused");
        assert!(!no_impacts.contains("inbound connections"));

        let impacts = vec![
            NameImpact {
                connection: "map".to_string(),
                side: NameImpactSide::Source,
                old_a: "@old".to_string(),
                old_b: "@one".to_string(),
                note: "first".to_string(),
                repair: NameRepair::Ready {
                    a: "@new".to_string(),
                    b: "@one".to_string(),
                },
            },
            NameImpact {
                connection: "map".to_string(),
                side: NameImpactSide::Source,
                old_a: "@old".to_string(),
                old_b: "@two".to_string(),
                note: "second".to_string(),
                repair: NameRepair::Ready {
                    a: "@new".to_string(),
                    b: "@two".to_string(),
                },
            },
        ];

        let rendered = render_name_impacts(&impacts, "old");
        assert_eq!(rendered.matches("--- covmap repair begin ---").count(), 1);
        assert_eq!(rendered.matches("--- covmap repair end ---").count(), 1);
        assert_eq!(
            rendered
                .matches("stored source endpoint '@old' is now broken")
                .count(),
            1
        );

        let script = rendered
            .lines()
            .skip_while(|line| *line != "--- covmap repair begin ---")
            .skip(1)
            .take_while(|line| *line != "--- covmap repair end ---")
            .collect::<Vec<_>>()
            .join("\n");
        let commands: Vec<_> = script.lines().collect();
        assert_eq!(commands.len(), 4);
        assert!(commands[..2]
            .iter()
            .all(|line| line.starts_with("covmap link ")));
        assert!(commands[2..]
            .iter()
            .all(|line| line.starts_with("covmap rm link ")));

        let shell = format!("covmap() {{ :; }}\n{script}");
        let status = Command::new("sh")
            .args(["-eu", "-c", &shell])
            .status()
            .unwrap();
        assert!(status.success());
    }
}
