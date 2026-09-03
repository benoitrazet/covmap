//! Ordered, resumable worklists over frozen coverings or connections.
//!
//! Covering iterators keep their original on-disk encoding. Connection
//! iterators are distinguished by `# kind=connection` and store one block per
//! link: the stored endpoint pair, two frozen endpoint snapshots, optional
//! immutable rationale, state, and optional mutable task note.

use crate::connection::{Connection, Link};
use crate::covering::{self, Covering, CoveringEntry};
use crate::repo::Repo;
use crate::store::atomic_write;
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::fs;
use std::io;

/// The state of a task in a worklist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Done,
    Skipped,
}

impl TaskState {
    fn as_str(self) -> &'static str {
        match self {
            TaskState::Pending => "pending",
            TaskState::Done => "done",
            TaskState::Skipped => "skipped",
        }
    }

    fn parse(s: &str) -> io::Result<TaskState> {
        match s {
            "pending" => Ok(TaskState::Pending),
            "done" => Ok(TaskState::Done),
            "skipped" => Ok(TaskState::Skipped),
            other => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unknown task state '{other}'"),
            )),
        }
    }
}

/// The enumeration order chosen at freeze time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// By path, then by start position — natural reading order (default).
    File,
    /// By label, then path, then start position — groups a concern.
    Label,
}

impl Order {
    pub fn as_str(self) -> &'static str {
        match self {
            Order::File => "file",
            Order::Label => "label",
        }
    }

    pub fn parse(s: &str) -> io::Result<Order> {
        match s {
            "file" => Ok(Order::File),
            "label" => Ok(Order::Label),
            other => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unknown order '{other}' (want 'file' or 'label')"),
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionOrder {
    Source,
    Target,
}

impl ConnectionOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
        }
    }

    pub fn parse(value: &str) -> io::Result<Self> {
        match value {
            "source" => Ok(Self::Source),
            "target" => Ok(Self::Target),
            other => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unknown connection order '{other}' (want 'source' or 'target')"),
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IterSource {
    Covering {
        covering: String,
        label: Option<String>,
        order: Order,
    },
    Connection {
        connection: String,
        source_covering: String,
        target_peer: String,
        target_covering: String,
        order: ConnectionOrder,
    },
}

impl IterSource {
    pub fn display(&self) -> String {
        match self {
            Self::Covering { covering, .. } => format!("covering {covering}"),
            Self::Connection { connection, .. } => format!("connection {connection}"),
        }
    }

    pub fn references_local_covering(&self, name: &str) -> bool {
        match self {
            Self::Covering { covering, .. } => covering == name,
            Self::Connection {
                source_covering,
                target_peer,
                target_covering,
                ..
            } => source_covering == name || (target_peer == "." && target_covering == name),
        }
    }

    fn validate(&self) -> io::Result<()> {
        match self {
            Self::Covering { covering, .. } => crate::repo::validate_covering_name(covering),
            Self::Connection {
                source_covering,
                target_peer,
                target_covering,
                ..
            } => {
                crate::repo::validate_covering_name(source_covering)?;
                crate::repo::validate_covering_name(target_covering)?;
                if crate::peer::valid_alias(target_peer) {
                    Ok(())
                } else {
                    Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("invalid iterator target peer '{target_peer}'"),
                    ))
                }
            }
        }
    }

    fn accepts(&self, body: &TaskBody) -> bool {
        matches!(
            (self, body),
            (Self::Covering { .. }, TaskBody::Segment(_))
                | (Self::Connection { .. }, TaskBody::Link(_))
        )
    }

    fn write_headers(&self, output: &mut String, cursor: Option<usize>) {
        match self {
            Self::Covering {
                covering,
                label,
                order,
            } => {
                writeln!(output, "# covering={covering}").unwrap();
                writeln!(output, "# order={}", order.as_str()).unwrap();
                if let Some(label) = label {
                    writeln!(output, "# label={label}").unwrap();
                }
            }
            Self::Connection {
                connection,
                source_covering,
                target_peer,
                target_covering,
                order,
            } => {
                output.push_str("# kind=connection\n");
                writeln!(output, "# connection={connection}").unwrap();
                writeln!(output, "# source_covering={source_covering}").unwrap();
                writeln!(output, "# target_peer={target_peer}").unwrap();
                writeln!(output, "# target_covering={target_covering}").unwrap();
                writeln!(output, "# order={}", order.as_str()).unwrap();
            }
        }
        if let Some(cursor) = cursor {
            writeln!(output, "# cursor={cursor}").unwrap();
        }
    }
}

pub type Snapshot = CoveringEntry;

fn freeze_snapshot(entry: &CoveringEntry) -> Snapshot {
    let mut snapshot = entry.clone();
    snapshot.message = None;
    snapshot
}

fn snapshot_matches(snapshot: &Snapshot, address: &str) -> bool {
    match address.strip_prefix('@') {
        Some(name) => snapshot.name.as_deref() == Some(name),
        None => snapshot.hash.starts_with(address),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkTask {
    pub stored_source: String,
    pub stored_target: String,
    pub source: Snapshot,
    pub target: Snapshot,
    pub rationale: String,
}

impl LinkTask {
    fn freeze(
        connection: &Connection,
        source_covering: &Covering,
        target_covering: &Covering,
        link: &Link,
    ) -> io::Result<Self> {
        Ok(Self {
            stored_source: link.a.clone(),
            stored_target: link.b.clone(),
            source: resolve_snapshot(connection, source_covering, &link.a, "source")?,
            target: resolve_snapshot(connection, target_covering, &link.b, "target")?,
            rationale: link.note.clone(),
        })
    }

    fn compare(&self, other: &Self, order: ConnectionOrder) -> Ordering {
        let positions = match order {
            ConnectionOrder::Source => self
                .source
                .cmp_position(&other.source)
                .then(self.target.cmp_position(&other.target)),
            ConnectionOrder::Target => self
                .target
                .cmp_position(&other.target)
                .then(self.source.cmp_position(&other.source)),
        };
        positions
            .then(self.stored_source.cmp(&other.stored_source))
            .then(self.stored_target.cmp(&other.stored_target))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskBody {
    Segment(Snapshot),
    Link(Box<LinkTask>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub body: TaskBody,
    pub state: TaskState,
    pub note: String,
}

impl Task {
    pub fn handle(&self) -> String {
        match &self.body {
            TaskBody::Segment(snapshot) => snapshot.display_handle(),
            TaskBody::Link(link) => format!(
                "{} -> {}",
                link.source.display_handle(),
                link.target.display_handle()
            ),
        }
    }

    pub fn print_line(&self) -> String {
        match &self.body {
            TaskBody::Segment(snapshot) => format!(
                "{}\t{}\t{}",
                snapshot.display_handle(),
                snapshot.label_display(),
                snapshot.loc()
            ),
            TaskBody::Link(link) => format!(
                "{}\t{}",
                link.source.display_handle(),
                link.target.display_handle()
            ),
        }
    }

    pub fn print_line_stateful(&self) -> String {
        match &self.body {
            TaskBody::Segment(_) => {
                let base = self.print_line();
                if self.note.is_empty() {
                    format!("{base}\t{}", self.state.as_str())
                } else {
                    format!(
                        "{base}\t{}\t{}",
                        self.state.as_str(),
                        crate::message::escape_field(&self.note)
                    )
                }
            }
            TaskBody::Link(link) => format!(
                "{}\t{}\t{}\t{}",
                self.print_line(),
                self.state.as_str(),
                crate::message::escape_field(&link.rationale),
                crate::message::escape_field(&self.note)
            ),
        }
    }

    pub fn segment(&self) -> Option<&Snapshot> {
        match &self.body {
            TaskBody::Segment(snapshot) => Some(snapshot),
            TaskBody::Link(_) => None,
        }
    }

    pub(crate) fn segment_mut(&mut self) -> Option<&mut Snapshot> {
        match &mut self.body {
            TaskBody::Segment(snapshot) => Some(snapshot),
            TaskBody::Link(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Iter {
    pub name: String,
    pub source: IterSource,
    pub cursor: Option<usize>,
    pub tasks: Vec<Task>,
}

pub fn freeze(cov: &Covering, order: Order, label: Option<&str>) -> Vec<Task> {
    let mut entries: Vec<&CoveringEntry> = cov
        .entries
        .iter()
        .filter(|e| label.map(|l| e.label == l).unwrap_or(true))
        .collect();
    match order {
        Order::File => entries.sort_by(|x, y| x.cmp_position(y)),
        Order::Label => entries.sort_by(|x, y| x.label.cmp(&y.label).then(x.cmp_position(y))),
    }
    entries
        .into_iter()
        .map(|e| Task {
            body: TaskBody::Segment(freeze_snapshot(e)),
            state: TaskState::Pending,
            note: String::new(),
        })
        .collect()
}

pub fn freeze_connection(
    connection: &Connection,
    source_covering: &Covering,
    target_covering: &Covering,
    order: ConnectionOrder,
) -> io::Result<Vec<Task>> {
    let mut links = connection
        .links
        .iter()
        .map(|link| LinkTask::freeze(connection, source_covering, target_covering, link))
        .collect::<io::Result<Vec<_>>>()?;
    links.sort_by(|left, right| left.compare(right, order));
    Ok(links
        .into_iter()
        .map(|link| Task {
            body: TaskBody::Link(Box::new(link)),
            state: TaskState::Pending,
            note: String::new(),
        })
        .collect())
}

fn resolve_snapshot(
    connection: &Connection,
    covering: &Covering,
    endpoint: &str,
    role: &str,
) -> io::Result<Snapshot> {
    covering::endpoint_to_index(covering, endpoint)
        .map(|index| freeze_snapshot(&covering.entries[index]))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "connection '{}': {role} endpoint '{endpoint}' is broken",
                    connection.name
                ),
            )
        })
}

impl Iter {
    fn validate(&self) -> io::Result<()> {
        self.source.validate()?;
        if self
            .tasks
            .iter()
            .all(|task| self.source.accepts(&task.body))
        {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "iterator source and task kinds disagree",
            ))
        }
    }

    pub fn write(&self, repo: &Repo) -> io::Result<()> {
        self.validate()?;
        atomic_write(&repo.iterators_dir().join(&self.name), &self.serialize())
    }

    pub fn serialize(&self) -> String {
        serialize_iter(self, true)
    }

    pub(crate) fn serialize_format4(&self) -> String {
        let IterSource::Covering { .. } = &self.source else {
            panic!("legacy iterator serialization requires a covering iterator");
        };
        serialize_iter(self, false)
    }

    pub(crate) fn write_format4(&self, repo: &Repo) -> io::Result<()> {
        let IterSource::Covering { .. } = &self.source else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "legacy iterator serialization requires a covering iterator",
            ));
        };
        self.validate()?;
        atomic_write(
            &repo.iterators_dir().join(&self.name),
            &self.serialize_format4(),
        )
    }

    pub fn read(repo: &Repo, name: &str) -> io::Result<Iter> {
        let raw = read_ref(repo, name)?;
        Self::parse(name, &raw)
    }

    pub(crate) fn parse(name: &str, raw: &str) -> io::Result<Iter> {
        let parser = RefParser::new(name, raw);
        let headers = parser.headers();
        let kind = headers
            .iter()
            .find_map(|(_, line)| line.strip_prefix("# kind="));
        match kind {
            None => parse_covering_iter(name, &headers, parser, true),
            Some("connection") => parse_connection_iter(name, &headers, parser),
            Some(other) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("iterator '{name}' has unknown kind '{other}'"),
            )),
        }
    }

    pub(crate) fn parse_format4(name: &str, raw: &str) -> io::Result<Iter> {
        let parser = RefParser::new(name, raw);
        let headers = parser.headers();
        if headers.iter().any(|(_, line)| line.starts_with("# kind=")) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("legacy iterator '{name}' cannot contain a kind tag"),
            ));
        }
        parse_covering_iter(name, &headers, parser, false)
    }

    pub(crate) fn read_format4(repo: &Repo, name: &str) -> io::Result<Iter> {
        let raw = read_ref(repo, name)?;
        Self::parse_format4(name, &raw)
    }

    pub fn list(repo: &Repo) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        let dir = repo.iterators_dir();
        if !dir.is_dir() {
            return Ok(out);
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with('.') && !crate::store::is_atomic_temp_name(&name) {
                out.push(name);
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn first_pending(&self) -> Option<usize> {
        self.tasks
            .iter()
            .position(|t| t.state == TaskState::Pending)
    }

    pub fn current_is_pending(&self) -> bool {
        self.active_index().is_some()
    }

    pub fn active_index(&self) -> Option<usize> {
        self.cursor.filter(|&index| {
            self.tasks
                .get(index)
                .is_some_and(|task| task.state == TaskState::Pending)
        })
    }

    pub fn is_finished(&self) -> bool {
        self.first_pending().is_none()
    }

    pub fn summary(&self) -> String {
        let (done, _active, skipped, total) = self.counts();
        let resolved = done + skipped;
        let head = format!("{resolved}/{total} resolved ({done} done, {skipped} skipped)");
        let tail = if self.is_finished() {
            "finished".to_string()
        } else if let Some(i) = self.active_index() {
            format!("active {}", self.tasks[i].handle())
        } else {
            let pending = total - resolved;
            format!("{pending} pending, no active task")
        };
        format!("{head} — {tail}")
    }

    pub fn pending_indices(&self) -> Vec<usize> {
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.state == TaskState::Pending)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn resolve_current(&mut self, state: TaskState, note: Option<String>) -> io::Result<usize> {
        let idx = self.cursor.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("cursor unset — run `covmap iter {} next` first", self.name),
            )
        })?;
        self.tasks[idx].state = state;
        self.tasks[idx].note = note.unwrap_or_default();
        Ok(idx)
    }

    pub fn counts(&self) -> (usize, usize, usize, usize) {
        let (done, skipped) =
            self.tasks
                .iter()
                .fold((0, 0), |(done, skipped), task| match task.state {
                    TaskState::Done => (done + 1, skipped),
                    TaskState::Skipped => (done, skipped + 1),
                    TaskState::Pending => (done, skipped),
                });
        (
            done,
            usize::from(self.current_is_pending()),
            skipped,
            self.tasks.len(),
        )
    }

    pub fn resolve_task(&self, addresses: &[String]) -> io::Result<usize> {
        match &self.source {
            IterSource::Covering { .. } => self.resolve_segment_task(addresses),
            IterSource::Connection { .. } => self.resolve_link_task(addresses),
        }
    }

    fn resolve_segment_task(&self, addresses: &[String]) -> io::Result<usize> {
        let [address] = addresses else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "covering iterator task address requires exactly one @name or hash prefix",
            ));
        };
        validate_snapshot_address(address)?;
        resolve_unique(
            self.tasks.iter().enumerate().filter_map(|(index, task)| {
                task.segment()
                    .is_some_and(|snapshot| snapshot_matches(snapshot, address))
                    .then_some(index)
            }),
            format!("no task matches '{address}' in iterator '{}'", self.name),
            |count| {
                format!(
                    "ambiguous: {count} tasks match '{address}' in iterator '{}'",
                    self.name
                )
            },
        )
    }

    fn resolve_link_task(&self, addresses: &[String]) -> io::Result<usize> {
        let [source_address, target_address] = addresses else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "connection iterator task address requires <source> <target>",
            ));
        };
        validate_snapshot_address(source_address)?;
        validate_snapshot_address(target_address)?;
        resolve_unique(
            self.tasks.iter().enumerate().filter_map(|(index, task)| {
                let TaskBody::Link(link) = &task.body else {
                    return None;
                };
                (snapshot_matches(&link.source, source_address)
                    && snapshot_matches(&link.target, target_address))
                .then_some(index)
            }),
            format!(
                "no task matches '{source_address}' -> '{target_address}' in iterator '{}'",
                self.name
            ),
            |count| {
                format!(
                    "ambiguous: {count} link tasks match '{source_address}' -> \
                     '{target_address}' in iterator '{}'",
                    self.name
                )
            },
        )
    }
}

fn read_ref(repo: &Repo, name: &str) -> io::Result<String> {
    let path = repo.iterators_dir().join(name);
    fs::read_to_string(&path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("iterator '{name}' not found at {}", path.display()),
        )
    })
}

fn resolve_unique(
    mut matches: impl Iterator<Item = usize>,
    missing: String,
    ambiguous: impl FnOnce(usize) -> String,
) -> io::Result<usize> {
    let Some(first) = matches.next() else {
        return Err(io::Error::new(io::ErrorKind::NotFound, missing));
    };
    if matches.next().is_none() {
        return Ok(first);
    }
    let count = 2 + matches.count();
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        ambiguous(count),
    ))
}

fn validate_snapshot_address(address: &str) -> io::Result<()> {
    if address.starts_with('@') || address.len() >= 2 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "task address must be '@name' or a hash prefix of at least 2 characters",
        ))
    }
}

fn serialize_iter(iter: &Iter, format5: bool) -> String {
    let mut output = String::new();
    iter.source.write_headers(&mut output, iter.cursor);
    for task in &iter.tasks {
        match (&iter.source, &task.body) {
            (IterSource::Covering { .. }, TaskBody::Segment(snapshot)) => {
                serialize_covering_task(&mut output, task, snapshot, format5)
            }
            (IterSource::Connection { .. }, TaskBody::Link(link)) => {
                serialize_link_task(&mut output, task, link)
            }
            _ => panic!("iterator source and task kinds disagree"),
        }
    }
    output
}

fn serialize_covering_task(output: &mut String, task: &Task, snapshot: &Snapshot, format5: bool) {
    write!(
        output,
        "{}\t{}",
        serialize_snapshot_fields(snapshot),
        task.state.as_str()
    )
    .unwrap();
    if format5 {
        output.push('\n');
        if !task.note.is_empty() {
            crate::message::push_stanza(output, "# note", &task.note);
        }
    } else if task.note.is_empty() {
        output.push('\n');
    } else {
        writeln!(output, "\t{}", task.note).unwrap();
    }
}

fn serialize_link_task(output: &mut String, task: &Task, link: &LinkTask) {
    writeln!(
        output,
        "link\t{}\t{}\t{}",
        link.stored_source,
        link.stored_target,
        task.state.as_str()
    )
    .unwrap();
    writeln!(
        output,
        "source\t{}",
        serialize_snapshot_fields(&link.source)
    )
    .unwrap();
    writeln!(
        output,
        "target\t{}",
        serialize_snapshot_fields(&link.target)
    )
    .unwrap();
    if !link.rationale.is_empty() {
        crate::message::push_stanza(output, "# rationale", &link.rationale);
    }
    if !task.note.is_empty() {
        crate::message::push_stanza(output, "# note", &task.note);
    }
}

fn serialize_snapshot_fields(snapshot: &Snapshot) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}",
        snapshot.hash,
        snapshot.file,
        covering::fmt_pos(snapshot.start_pos()),
        covering::fmt_pos(snapshot.end_pos()),
        snapshot.label,
        snapshot.name.as_deref().unwrap_or("")
    )
}

fn parse_covering_iter(
    name: &str,
    headers: &RefHeaders<'_>,
    mut parser: RefParser<'_>,
    format5: bool,
) -> io::Result<Iter> {
    let covering = header_value(headers, "covering").unwrap_or("").to_string();
    let order = parse_header(name, headers, "order", Order::parse)?.unwrap_or(Order::File);
    let label = header_value(headers, "label").map(str::to_string);
    let cursor = parse_header(name, headers, "cursor", parse_cursor)?;
    let mut tasks = Vec::new();
    while let Some(line) = parser.line() {
        if crate::message::is_note_header(line) {
            return Err(parser.error("note stanza does not immediately follow a task row"));
        }
        if line.is_empty() || line.starts_with('#') {
            parser.advance();
        } else {
            tasks.push(parser.covering_task(line, format5)?);
        }
    }
    finish_iter(
        name,
        IterSource::Covering {
            covering,
            label,
            order,
        },
        cursor,
        tasks,
    )
}

fn parse_connection_iter(
    name: &str,
    headers: &RefHeaders<'_>,
    mut parser: RefParser<'_>,
) -> io::Result<Iter> {
    let connection = header_value(headers, "connection")
        .unwrap_or("")
        .to_string();
    let source_covering = header_value(headers, "source_covering")
        .unwrap_or("")
        .to_string();
    let target_peer = header_value(headers, "target_peer")
        .unwrap_or("")
        .to_string();
    let target_covering = header_value(headers, "target_covering")
        .unwrap_or("")
        .to_string();
    let order = parse_header(name, headers, "order", ConnectionOrder::parse)?
        .unwrap_or(ConnectionOrder::Source);
    let cursor = parse_header(name, headers, "cursor", parse_cursor)?;
    let mut tasks = Vec::new();
    while let Some(line) = parser.line() {
        if line.starts_with("link\t") {
            tasks.push(parser.link_task(line)?);
        } else if line.is_empty() || line.starts_with('#') {
            if is_rationale_header(line) || crate::message::is_note_header(line) {
                return Err(parser.error("orphan or out-of-order task stanza"));
            }
            parser.advance();
        } else {
            return Err(parser.error("expected a link task block"));
        }
    }
    if connection.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("iterator '{name}' is missing connection metadata"),
        ));
    }
    let source = IterSource::Connection {
        connection,
        source_covering,
        target_peer,
        target_covering,
        order,
    };
    finish_iter(name, source, cursor, tasks)
}

type RefHeaders<'a> = Vec<(usize, &'a str)>;

fn header_value<'a>(headers: &RefHeaders<'a>, key: &str) -> Option<&'a str> {
    let prefix = format!("# {key}=");
    headers
        .iter()
        .filter_map(|(_, line)| line.strip_prefix(&prefix))
        .next_back()
}

fn parse_header<T>(
    name: &str,
    headers: &RefHeaders<'_>,
    key: &str,
    parse: impl FnOnce(&str) -> io::Result<T> + Copy,
) -> io::Result<Option<T>> {
    let prefix = format!("# {key}=");
    headers
        .iter()
        .filter_map(|(line, value)| value.strip_prefix(&prefix).map(|value| (*line, value)))
        .next_back()
        .map(|(line, value)| {
            parse(value).map_err(|error| iterator_line_error(name, line, &error.to_string()))
        })
        .transpose()
}

fn is_rationale_header(line: &str) -> bool {
    line.strip_prefix("# rationale")
        .is_some_and(|rest| rest.is_empty() || rest.chars().next().is_some_and(char::is_whitespace))
}

fn parse_cursor(value: &str) -> io::Result<usize> {
    value.trim().parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad cursor index '{value}'"),
        )
    })
}

fn parse_snapshot_fields(iterator: &str, line: usize, parts: &[&str]) -> io::Result<Snapshot> {
    if parts.len() != 6 {
        return Err(iterator_line_error(
            iterator,
            line,
            "snapshot needs six TAB-delimited fields",
        ));
    }
    let (a, a_col) = covering::parse_pos_field(parts[2])
        .map_err(|error| iterator_line_error(iterator, line, &error.to_string()))?;
    let (b, b_col) = covering::parse_pos_field(parts[3])
        .map_err(|error| iterator_line_error(iterator, line, &error.to_string()))?;
    Ok(CoveringEntry {
        hash: parts[0].to_string(),
        file: parts[1].to_string(),
        a,
        a_col,
        b,
        b_col,
        label: parts[4].to_string(),
        name: (!parts[5].is_empty()).then(|| parts[5].to_string()),
        message: None,
    })
}

fn finish_iter(
    name: &str,
    source: IterSource,
    cursor: Option<usize>,
    tasks: Vec<Task>,
) -> io::Result<Iter> {
    let iter = Iter {
        name: name.to_string(),
        source,
        cursor: cursor.filter(|&index| index < tasks.len()),
        tasks,
    };
    iter.validate().map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("iterator '{name}': {error}"),
        )
    })?;
    Ok(iter)
}

struct RefParser<'a> {
    iterator: &'a str,
    lines: Vec<&'a str>,
    index: usize,
}

impl<'a> RefParser<'a> {
    fn new(iterator: &'a str, raw: &'a str) -> Self {
        Self {
            iterator,
            lines: raw.lines().collect(),
            index: 0,
        }
    }

    fn line(&self) -> Option<&'a str> {
        self.lines.get(self.index).copied()
    }

    fn headers(&self) -> RefHeaders<'a> {
        let mut headers = Vec::new();
        let mut index = 0;
        while let Some(&line) = self.lines.get(index) {
            let prefix = if crate::message::is_note_header(line) {
                Some("# note ")
            } else if is_rationale_header(line) {
                Some("# rationale ")
            } else {
                None
            };
            if let Some(end) = prefix.and_then(|prefix| self.stanza_end(index, line, prefix)) {
                index = end;
            } else {
                headers.push((index + 1, line));
                index += 1;
            }
        }
        headers
    }

    fn stanza_end(&self, index: usize, header: &str, prefix: &str) -> Option<usize> {
        let count = crate::message::parse_line_count(header, prefix).ok()?;
        if count == 0 {
            return None;
        }
        let end = index.checked_add(1)?.checked_add(count)?;
        (end <= self.lines.len()).then_some(end)
    }

    fn advance(&mut self) {
        self.index += 1;
    }

    fn error(&self, detail: &str) -> io::Error {
        iterator_line_error(self.iterator, self.index + 1, detail)
    }

    fn covering_task(&mut self, line: &'a str, format5: bool) -> io::Result<Task> {
        let parts: Vec<&str> = if format5 {
            line.split('\t').collect()
        } else {
            line.splitn(8, '\t').collect()
        };
        if (format5 && parts.len() != 7) || (!format5 && parts.len() < 7) {
            return Err(self.error(if format5 {
                "format-5 task row must have exactly seven TAB-delimited fields"
            } else {
                "format-4 task row needs at least seven TAB-delimited fields"
            }));
        }
        let snapshot = parse_snapshot_fields(self.iterator, self.index + 1, &parts[..6])?;
        let state = TaskState::parse(parts[6]).map_err(|error| self.error(&error.to_string()))?;
        let mut note = if format5 {
            String::new()
        } else {
            parts.get(7).copied().unwrap_or("").to_string()
        };
        self.advance();
        if format5 && self.line().is_some_and(crate::message::is_note_header) {
            note = self.stanza("# note ", "note")?;
        }
        Ok(Task {
            body: TaskBody::Segment(snapshot),
            state,
            note,
        })
    }

    fn link_task(&mut self, line: &'a str) -> io::Result<Task> {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 4 {
            return Err(self.error("link row must have exactly four TAB-delimited fields"));
        }
        let state = TaskState::parse(parts[3]).map_err(|error| self.error(&error.to_string()))?;
        self.advance();
        let source = self.snapshot_row("source")?;
        let target = self.snapshot_row("target")?;
        let rationale = self.optional_stanza(is_rationale_header, "# rationale ", "rationale")?;
        let note = self.optional_stanza(crate::message::is_note_header, "# note ", "note")?;
        Ok(Task {
            body: TaskBody::Link(Box::new(LinkTask {
                stored_source: parts[1].to_string(),
                stored_target: parts[2].to_string(),
                source,
                target,
                rationale,
            })),
            state,
            note,
        })
    }

    fn snapshot_row(&mut self, role: &str) -> io::Result<Snapshot> {
        let Some(line) = self.line() else {
            return Err(self.error(&format!("missing {role} snapshot row")));
        };
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 7 || parts[0] != role {
            return Err(self.error(&format!(
                "{role} snapshot row must have seven TAB-delimited fields"
            )));
        }
        let snapshot = parse_snapshot_fields(self.iterator, self.index + 1, &parts[1..])?;
        self.advance();
        Ok(snapshot)
    }

    fn optional_stanza(
        &mut self,
        is_header: fn(&str) -> bool,
        prefix: &str,
        kind: &str,
    ) -> io::Result<String> {
        if self.line().is_some_and(is_header) {
            self.stanza(prefix, kind)
        } else {
            Ok(String::new())
        }
    }

    fn stanza(&mut self, prefix: &str, kind: &str) -> io::Result<String> {
        let header = self
            .line()
            .ok_or_else(|| self.error(&format!("missing {kind} stanza header")))?;
        let count = crate::message::parse_line_count(header, prefix)
            .map_err(|_| self.error(&format!("malformed {kind} stanza header")))?;
        if count == 0 {
            return Err(self.error(&format!("{kind} stanza must contain at least one line")));
        }
        let (body, end) = crate::message::read_body(&self.lines, self.index + 1, count, kind)
            .map_err(|error| self.error(&error.to_string()))?;
        self.index = end;
        Ok(body)
    }
}

fn iterator_line_error(iterator: &str, line: usize, detail: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("iterator '{iterator}' line {line}: {detail}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Link;
    use crate::segment::{self, Segment};

    fn temp_repo() -> Repo {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "covmap-iterator-test-{nonce}-{sequence}-{}",
            std::process::id()
        ));
        fs::create_dir_all(root.join(".covmap/objects")).unwrap();
        fs::create_dir_all(root.join(".covmap/iterators")).unwrap();
        Repo { root }
    }

    fn entry(
        repo: &Repo,
        file: &str,
        line: usize,
        content: &str,
        name: Option<&str>,
    ) -> CoveringEntry {
        let segment = Segment {
            file: file.to_string(),
            a: line,
            b: line,
            label: "mapped".to_string(),
            content: content.to_string(),
        };
        CoveringEntry {
            hash: segment::write_object(&repo.objects_dir(), &segment).unwrap(),
            file: file.to_string(),
            a: line,
            a_col: None,
            b: line,
            b_col: None,
            label: "mapped".to_string(),
            name: name.map(str::to_string),
            message: None,
        }
    }

    fn covering(name: &str, entries: Vec<CoveringEntry>) -> Covering {
        Covering {
            name: name.to_string(),
            entries,
        }
    }

    fn covering_iter(repo: &Repo) -> Iter {
        let covering = covering(
            "main",
            vec![
                entry(repo, "a.md", 1, "one\n", Some("one")),
                entry(repo, "b.md", 1, "two\n", None),
            ],
        );
        Iter {
            name: "work".to_string(),
            source: IterSource::Covering {
                covering: "main".to_string(),
                label: None,
                order: Order::File,
            },
            cursor: None,
            tasks: freeze(&covering, Order::File, None),
        }
    }

    #[test]
    fn covering_encoding_remains_unchanged() {
        let repo = temp_repo();
        let iter = covering_iter(&repo);
        let snapshot = iter.tasks[0].segment().unwrap();
        assert_eq!(
            iter.serialize(),
            format!(
                "# covering=main\n# order=file\n\
                 {}\ta.md\t1\t1\tmapped\tone\tpending\n\
                 {}\tb.md\t1\t1\tmapped\t\tpending\n",
                snapshot.hash,
                iter.tasks[1].segment().unwrap().hash
            )
        );
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn covering_roundtrip_preserves_multiline_task_note() {
        let repo = temp_repo();
        let mut iter = covering_iter(&repo);
        iter.cursor = Some(0);
        iter.tasks[0].state = TaskState::Done;
        iter.tasks[0].note = "verdict\n# kind=connection\n# order=label\n# cursor=99".to_string();
        iter.write(&repo).unwrap();

        let raw = iter.serialize();
        let parsed = Iter::read(&repo, "work").unwrap();
        assert_eq!(parsed, iter);
        assert_eq!(parsed.serialize(), raw);
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn connection_freeze_orders_and_addresses_frozen_pairs() {
        let repo = temp_repo();
        let source = covering(
            "source",
            vec![
                entry(&repo, "source.md", 20, "late\n", Some("late")),
                entry(&repo, "source.md", 2, "early\n", Some("early")),
            ],
        );
        let target = covering(
            "target",
            vec![
                entry(&repo, "target.rs", 30, "third\n", Some("third")),
                entry(&repo, "target.rs", 3, "first\n", Some("first")),
            ],
        );
        let connection = Connection {
            name: "map".to_string(),
            source_covering: "source".to_string(),
            target_peer: ".".to_string(),
            target_covering: "target".to_string(),
            links: vec![
                Link {
                    a: "@late".to_string(),
                    b: "@first".to_string(),
                    note: "late rationale".to_string(),
                },
                Link {
                    a: "@early".to_string(),
                    b: "@third".to_string(),
                    note: "early rationale".to_string(),
                },
            ],
        };
        let tasks =
            freeze_connection(&connection, &source, &target, ConnectionOrder::Source).unwrap();
        let iter = Iter {
            name: "review".to_string(),
            source: IterSource::Connection {
                connection: "map".to_string(),
                source_covering: "source".to_string(),
                target_peer: ".".to_string(),
                target_covering: "target".to_string(),
                order: ConnectionOrder::Source,
            },
            cursor: None,
            tasks,
        };
        assert_eq!(iter.tasks[0].handle(), "@early -> @third");
        assert_eq!(
            iter.resolve_task(&["@late".to_string(), "@first".to_string()])
                .unwrap(),
            1
        );
        assert!(iter.resolve_task(&["@early".to_string()]).is_err());
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn connection_roundtrip_separates_rationale_and_task_note() {
        let repo = temp_repo();
        let source = covering(
            "source",
            vec![entry(&repo, "source.md", 1, "source\n", Some("source"))],
        );
        let target = covering(
            "target",
            vec![entry(&repo, "target.rs", 1, "target\n", Some("target"))],
        );
        let connection = Connection {
            name: "map".to_string(),
            source_covering: "source".to_string(),
            target_peer: "impl".to_string(),
            target_covering: "target".to_string(),
            links: vec![Link {
                a: "@source".to_string(),
                b: "@target".to_string(),
                note: "claim\n# order=target\n# cursor=99".to_string(),
            }],
        };
        let mut iter = Iter {
            name: "review".to_string(),
            source: IterSource::Connection {
                connection: "map".to_string(),
                source_covering: "source".to_string(),
                target_peer: "impl".to_string(),
                target_covering: "target".to_string(),
                order: ConnectionOrder::Source,
            },
            cursor: Some(0),
            tasks: freeze_connection(&connection, &source, &target, ConnectionOrder::Source)
                .unwrap(),
        };
        iter.tasks[0].state = TaskState::Done;
        iter.tasks[0].note = "reviewed\n# order=target\n# connection=other".to_string();
        iter.write(&repo).unwrap();

        let raw = fs::read_to_string(repo.iterators_dir().join("review")).unwrap();
        assert!(raw.contains(
            "# rationale 3\nclaim\n# order=target\n# cursor=99\n\
             # note 3\nreviewed\n# order=target\n# connection=other\n"
        ));
        let parsed = Iter::read(&repo, "review").unwrap();
        assert_eq!(parsed, iter);
        assert_eq!(parsed.serialize(), raw);
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn connection_parser_rejects_reversed_stanzas() {
        let raw = "# kind=connection\n\
                   # connection=map\n\
                   # source_covering=source\n\
                   # target_peer=.\n\
                   # target_covering=target\n\
                   # order=source\n\
                   link\t@source\t@target\tpending\n\
                   source\taaaaaaaaaaaaaaaa\ts.md\t1\t1\tmapped\tsource\n\
                   target\tbbbbbbbbbbbbbbbb\tt.rs\t1\t1\tmapped\ttarget\n\
                   # note 1\n\
                   verdict\n\
                   # rationale 1\n\
                   reason\n";
        assert!(Iter::parse("review", raw)
            .unwrap_err()
            .to_string()
            .contains("orphan or out-of-order"));
    }

    #[test]
    fn enumeration_state_is_shared_by_both_task_kinds() {
        let repo = temp_repo();
        let mut iter = covering_iter(&repo);
        assert_eq!(iter.first_pending(), Some(0));
        iter.cursor = Some(0);
        assert!(iter.current_is_pending());
        iter.resolve_current(TaskState::Skipped, Some("not needed".to_string()))
            .unwrap();
        assert_eq!(iter.first_pending(), Some(1));
        iter.tasks[1].state = TaskState::Done;
        assert!(iter.is_finished());
        assert_eq!(
            iter.summary(),
            "2/2 resolved (1 done, 1 skipped) — finished"
        );
        fs::remove_dir_all(repo.root).unwrap();
    }

    #[test]
    fn out_of_range_cursor_is_cleared_on_read() {
        let repo = temp_repo();
        let mut iter = covering_iter(&repo);
        iter.cursor = Some(0);
        iter.write(&repo).unwrap();
        let path = repo.iterators_dir().join("work");
        let raw = fs::read_to_string(&path)
            .unwrap()
            .replace("# cursor=0", "# cursor=99");
        fs::write(&path, raw).unwrap();
        assert_eq!(Iter::read(&repo, "work").unwrap().cursor, None);
        fs::remove_dir_all(repo.root).unwrap();
    }
}
