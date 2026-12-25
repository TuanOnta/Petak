//! Reads a CSV file. Every row is checked before anything is saved.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use petak_core::{
    ids::AssetId,
    snapshot::{ADDRESSES, End, Evidence, Snapshot, SnapshotAsset, SnapshotEdge, addresses},
    types::{AssetType, EdgeKind, Technology},
};

pub const MOST_ROWS: usize = 200_000;
pub const MOST_BYTES: usize = 50 * 1024 * 1024;
const EXAMPLES: usize = 3;

/// What a column can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Column {
    Name,
    Type,
    Id,
    Team,
    CalledBy,
    RunsOn,
    Namespace,
    Technology,
    Address,
}

impl Column {
    pub const ALL: [Column; 9] = [
        Column::Name,
        Column::Type,
        Column::Id,
        Column::Team,
        Column::CalledBy,
        Column::RunsOn,
        Column::Namespace,
        Column::Technology,
        Column::Address,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Column::Name => "name",
            Column::Type => "type",
            Column::Id => "id",
            Column::Team => "team",
            Column::CalledBy => "called_by",
            Column::RunsOn => "runs_on",
            Column::Namespace => "namespace",
            Column::Technology => "technology",
            Column::Address => "address",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Column::ALL.into_iter().find(|column| column.id() == id)
    }

    /// Other names that people give to this column, the clearest first.
    const fn also(self) -> &'static [&'static str] {
        match self {
            Column::Name => &["asset name", "asset", "hostname", "host name", "server name", "server", "resource"],
            Column::Type => &["asset type", "kind", "category", "class"],
            Column::Id => &["asset id", "external id", "uuid", "serial number", "serial"],
            Column::Team => &["owner", "owner team", "team name", "owned by", "unit", "department", "squad"],
            Column::CalledBy => &["called by", "used by", "upstream", "upstreams", "callers", "consumers", "clients"],
            Column::RunsOn => &["runs on", "host", "hosted on", "hypervisor", "node", "parent host"],
            Column::Namespace => &["project", "environment"],
            Column::Technology => &["software", "product", "engine", "tech"],
            Column::Address => {
                &["addresses", "ip address", "ip addresses", "ip", "ips", "fqdn", "url", "domain", "dns name"]
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    #[error("The file is larger than 50 MB.")]
    TooLarge,
    #[error("The file has more than 200,000 rows.")]
    TooManyRows,
    #[error("The file is empty.")]
    Empty,
    #[error("The file is not UTF-8 text. Save it as \"CSV UTF-8\" and try again.")]
    NotText,
    #[error("The file cannot be read as CSV after row {0}.")]
    NotCsv(u64),
    #[error("Choose which column holds the {}.", .0.id())]
    NoColumn(Column),
    #[error("Two columns are both used as {}.", .0.id())]
    SameTwice(Column),
    #[error("The columns do not fit this file.")]
    WrongColumns,
}

/// Something wrong with one row. The first row under the column names is row 2, as in a spreadsheet.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    pub row: u64,
    pub message: String,
}

/// One column of the file, with what it seems to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileColumn {
    pub name: String,
    pub examples: Vec<String>,
    pub holds: Option<Column>,
}

#[derive(Clone, Debug)]
struct Row {
    number: u64,
    asset: SnapshotAsset,
    called_by: Vec<String>,
    runs_on: Option<String>,
}

/// A file that was read, but whose references to other assets are not resolved yet.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub columns: Vec<FileColumn>,
    pub rows: u64,
    good: Vec<Row>,
    problems: Vec<Problem>,
}

/// A file that was checked completely.
#[derive(Clone, Debug)]
pub struct Checked {
    /// The good rows only. It is complete when every row is good.
    pub snapshot: Snapshot,
    pub problems: Vec<Problem>,
}

fn guess(names: &[String]) -> Vec<Option<Column>> {
    let plain: Vec<String> = names.iter().map(|name| name.trim().to_lowercase().replace(['_', '-'], " ")).collect();
    let mut holds: Vec<Option<Column>> = vec![None; names.len()];
    let mut find = |column: Column, text: &str| {
        if !holds.contains(&Some(column))
            && let Some(place) = plain.iter().position(|name| name == text)
            && let Some(free @ None) = holds.get_mut(place)
        {
            *free = Some(column);
        }
    };
    // The exact names first, so that no other guess takes them.
    for column in Column::ALL {
        find(column, &column.id().replace('_', " "));
    }
    for column in Column::ALL {
        for name in column.also() {
            find(column, name);
        }
    }
    holds
}

/// What every column seems to hold, before a person has looked at it.
fn columns(names: Vec<String>, holds: Vec<Option<Column>>, examples: &[Vec<String>]) -> Vec<FileColumn> {
    names
        .into_iter()
        .zip(holds)
        .enumerate()
        .map(|(place, (name, holds))| FileColumn {
            name,
            holds,
            examples: examples.iter().filter_map(|row| row.get(place)).cloned().collect(),
        })
        .collect()
}

fn reader(text: &str, separator: u8) -> csv::Reader<&[u8]> {
    csv::ReaderBuilder::new().flexible(true).trim(csv::Trim::All).delimiter(separator).from_reader(text.as_bytes())
}

/// What is between the columns. Excel writes semicolons in every language with a comma in its numbers. Whatever makes
/// more columns out of the first row is right.
fn separator(text: &str) -> u8 {
    let columns = |separator| reader(text, separator).headers().map_or(0, csv::StringRecord::len);
    if columns(b';') > columns(b',') { b';' } else { b',' }
}

/// Reads the file. `chosen` says what every column holds; without it, the names of the columns decide.
/// `teams` are the names of all teams in lower case.
pub fn read(file: &[u8], chosen: Option<Vec<Option<Column>>>, teams: &BTreeSet<String>) -> Result<Sheet, FileError> {
    if file.len() > MOST_BYTES {
        return Err(FileError::TooLarge);
    }
    let text = std::str::from_utf8(file).map_err(|_| FileError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = reader(text, separator(text));
    let names: Vec<String> = reader.headers().map_err(|_| FileError::NotCsv(1))?.iter().map(str::to_owned).collect();
    if names.iter().all(String::is_empty) {
        return Err(FileError::Empty);
    }
    let holds = match chosen {
        Some(chosen) if chosen.len() != names.len() => return Err(FileError::WrongColumns),
        Some(chosen) => chosen,
        None => guess(&names),
    };
    for column in Column::ALL {
        if holds.iter().filter(|held| **held == Some(column)).count() > 1 {
            return Err(FileError::SameTwice(column));
        }
    }

    let mut examples: Vec<Vec<String>> = Vec::new();
    let (mut good, mut problems) = (Vec::new(), Vec::new());
    let mut rows = 0;
    let mut ids: HashMap<String, u64> = HashMap::new();
    for record in reader.records() {
        let record = record.map_err(|_| FileError::NotCsv(rows + 1))?;
        rows += 1;
        if rows > MOST_ROWS as u64 {
            return Err(FileError::TooManyRows);
        }
        let number = rows + 1;
        if examples.len() < EXAMPLES {
            examples.push(record.iter().map(|cell| cell.chars().take(80).collect()).collect());
        }
        match row(&record, &holds, number, teams) {
            Ok(row) => match ids.get(&row.asset.external_id) {
                Some(first) => {
                    problems.push(Problem { row: number, message: format!("Row {first} is the same asset") })
                }
                None => {
                    ids.insert(row.asset.external_id.clone(), number);
                    good.push(row);
                }
            },
            Err(message) => problems.push(Problem { row: number, message }),
        }
    }
    if rows == 0 {
        return Err(FileError::Empty);
    }
    Ok(Sheet { columns: columns(names, holds, &examples), rows, good, problems })
}

fn row(
    record: &csv::StringRecord,
    holds: &[Option<Column>],
    number: u64,
    teams: &BTreeSet<String>,
) -> Result<Row, String> {
    let cell = |column: Column| -> Option<&str> {
        let place = holds.iter().position(|held| *held == Some(column))?;
        record.get(place).filter(|text| !text.is_empty())
    };
    let name = cell(Column::Name).ok_or("There is no name")?;
    let kind = cell(Column::Type).ok_or("There is no type")?;
    let asset_type = AssetType::from_text(kind);
    if let Some(team) = cell(Column::Team).filter(|team| !teams.contains(&team.to_lowercase())) {
        return Err(format!("There is no team called {}", short(team)));
    }
    let type_key = match &asset_type {
        AssetType::Known(known) => known.id().to_owned(),
        AssetType::Unknown { raw } => raw.to_lowercase(),
    };
    let asset = SnapshotAsset {
        external_id: cell(Column::Id).map_or_else(|| format!("{type_key}/{name}"), str::to_owned),
        asset_type: kind.to_owned(),
        technology: cell(Column::Technology).and_then(technology),
        name: name.to_owned(),
        namespace: cell(Column::Namespace).map(str::to_owned),
        team: cell(Column::Team).map(str::to_owned),
        details: cell(Column::Address)
            .and_then(|text| addresses(text.split([';', ',', ' ']).map(host_of)))
            .map(|addresses| BTreeMap::from([(ADDRESSES.to_owned(), addresses)]))
            .unwrap_or_default(),
        ..SnapshotAsset::default()
    };
    if let Some(problem) = asset.refusal() {
        return Err(problem);
    }
    let called_by = cell(Column::CalledBy)
        .map(|names| names.split(';').map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
    Ok(Row { number, asset, called_by, runs_on: cell(Column::RunsOn).map(str::to_owned) })
}

/// `https://shop.example:8443/cart` is reached at `shop.example`.
fn host_of(text: &str) -> &str {
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    // An IPv6 address has more than one colon, and none of them starts a port.
    match host.split_once(':') {
        Some((name, port)) if !port.contains(':') => name,
        Some(_) | None => host,
    }
}

fn technology(text: &str) -> Option<String> {
    Technology::from_id(&text.to_lowercase().replace([' ', '_'], "-"))
        .or_else(|| Technology::ALL.iter().copied().find(|known| known.name().eq_ignore_ascii_case(text)))
        .map(|known| known.id().to_owned())
}

fn short(text: &str) -> String {
    let start: String = text.chars().take(60).collect();
    if start.len() < text.len() { format!("{start}…") } else { start }
}

/// What a reference leads to.
enum Lead {
    To(End),
    Nothing,
    Several,
}

/// What another source has under an ID or a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    One(AssetId),
    /// Several can be meant. The text says how to write the right one.
    Several(String),
    Nothing,
}

/// The rows of a file by ID and by name. A name that two rows share leads nowhere.
#[derive(Default)]
struct Names {
    ids: HashMap<String, End>,
    names: HashMap<String, Option<End>>,
}

impl Names {
    fn add(&mut self, id: &str, name: &str) {
        let end = End::Here(id.to_owned());
        self.ids.entry(id.to_owned()).or_insert_with(|| end.clone());
        self.names
            .entry(name.to_owned())
            .and_modify(|known| {
                if known.as_ref() != Some(&end) {
                    *known = None;
                }
            })
            .or_insert_with(|| Some(end));
    }

    fn find(&self, text: &str) -> Lead {
        match (self.ids.get(text), self.names.get(text)) {
            (Some(end), _) | (None, Some(Some(end))) => Lead::To(end.clone()),
            (None, Some(None)) => Lead::Several,
            (None, None) => Lead::Nothing,
        }
    }
}

impl Sheet {
    /// The file cannot be imported without these.
    pub fn missing_column(&self) -> Option<FileError> {
        [Column::Name, Column::Type]
            .into_iter()
            .find(|needed| !self.columns.iter().any(|column| column.holds == Some(*needed)))
            .map(FileError::NoColumn)
    }

    /// References that no row of this file answers. Look them up in the other sources.
    pub fn unanswered(&self) -> Vec<String> {
        let here = self.here(&self.good);
        let unanswered: BTreeSet<&String> = self
            .good
            .iter()
            .flat_map(|row| row.called_by.iter().chain(&row.runs_on))
            .filter(|text| matches!(here.find(text), Lead::Nothing))
            .collect();
        unanswered.into_iter().cloned().collect()
    }

    fn here(&self, rows: &[Row]) -> Names {
        let mut here = Names::default();
        for row in rows {
            here.add(&row.asset.external_id, &row.asset.name);
        }
        here
    }

    /// Resolves the references. `elsewhere` looks for what this file does not have in the other sources.
    pub fn check(self, elsewhere: &dyn Fn(&str) -> Found) -> Checked {
        let every_row = self.here(&self.good);
        let mut problems = self.problems.clone();
        let mut good = self.good.clone();
        // A row that is left out can be what another row points to, so check until nothing changes.
        loop {
            let here = self.here(&good);
            let find = |text: &str| match here.find(text) {
                Lead::To(end) => Ok(end),
                Lead::Several => Err(format!("Several assets are called {}. Use an ID instead", short(text))),
                Lead::Nothing if !matches!(every_row.find(text), Lead::Nothing) => {
                    Err(format!("The row of {} has a problem too", short(text)))
                }
                Lead::Nothing => match elsewhere(text) {
                    Found::One(asset) => Ok(End::Other(asset)),
                    Found::Several(how) => Err(how),
                    Found::Nothing => Err(format!("There is no asset called {}", short(text))),
                },
            };
            let mut edges = Vec::new();
            let mut bad: BTreeSet<u64> = BTreeSet::new();
            for row in &good {
                let itself = End::Here(row.asset.external_id.clone());
                let evidence = |column: Column| Evidence {
                    over: None,
                    found_in: Some("CSV file".to_owned()),
                    object: Some(format!("{}, row {}", column.id(), row.number)),
                };
                let callers = row.called_by.iter().map(|text| (EdgeKind::Calls, Column::CalledBy, text));
                let hosts = row.runs_on.iter().map(|text| (EdgeKind::RunsOn, Column::RunsOn, text));
                for (kind, column, text) in callers.chain(hosts) {
                    match find(text) {
                        Err(message) => {
                            if bad.insert(row.number) {
                                problems.push(Problem { row: row.number, message });
                            }
                        }
                        Ok(end) if end == itself => {}
                        Ok(end) => {
                            let (from, to) =
                                if kind == EdgeKind::RunsOn { (itself.clone(), end) } else { (end, itself.clone()) };
                            edges.push(SnapshotEdge { from, to, kind, evidence: evidence(column) });
                        }
                    }
                }
            }
            if bad.is_empty() {
                problems.sort();
                let snapshot = Snapshot {
                    complete: problems.is_empty(),
                    assets: good.into_iter().map(|row| row.asset).collect(),
                    edges,
                    clues: Vec::new(),
                    problems: problems
                        .iter()
                        .map(|problem| format!("Row {}: {}", problem.row, problem.message))
                        .collect(),
                };
                return Checked { snapshot, problems };
            }
            good.retain(|row| !bad.contains(&row.number));
        }
    }
}

#[cfg(test)]
mod tests {
    use petak_core::types::KnownType;

    use super::*;

    fn teams() -> BTreeSet<String> {
        ["merchant", "payment"].map(str::to_owned).into()
    }

    fn sheet(text: &str) -> Sheet {
        read(text.as_bytes(), None, &teams()).unwrap()
    }

    /// There is no other source.
    fn nowhere(_: &str) -> Found {
        Found::Nothing
    }

    fn problems(checked: &Checked) -> Vec<(u64, &str)> {
        checked.problems.iter().map(|problem| (problem.row, problem.message.as_str())).collect()
    }

    #[test]
    fn guesses_columns_from_their_names() {
        let sheet = sheet("Hostname,Rack,IP,Unit,Upstream,kind\nsrv-1,B7,192.0.2.14,Merchant,,server\n");
        let holds: Vec<Option<Column>> = sheet.columns.iter().map(|column| column.holds).collect();
        let (name, team, callers) = (Some(Column::Name), Some(Column::Team), Some(Column::CalledBy));
        assert_eq!(holds, [name, None, Some(Column::Address), team, callers, Some(Column::Type)]);
        assert_eq!(sheet.columns[0].examples, ["srv-1"]);
        assert_eq!(sheet.missing_column(), None);
        // An exact name wins over a guess.
        assert_eq!(guess(&["host".to_owned(), "name".to_owned()]), [Some(Column::RunsOn), Some(Column::Name)]);
    }

    #[test]
    fn addresses_come_without_anything_around_them() {
        let text = "name,type,address\n\
            a,server,192.0.2.14; A.example.\n\
            b,server,\"https://user:secret@shop.example:8443/cart?id=1, 2001:db8::17\"\n\
            c,server,rack 7\n";
        let checked = sheet(text).check(&nowhere);
        assert!(checked.problems.is_empty());
        let addresses: Vec<Option<&str>> =
            checked.snapshot.assets.iter().map(|asset| asset.details.get(ADDRESSES).map(String::as_str)).collect();
        assert_eq!(addresses, [Some("192.0.2.14, a.example"), Some("shop.example, 2001:db8::17"), None]);
    }

    #[test]
    fn a_person_can_choose_other_columns() {
        let file = b"a,b\nserver,srv-1\n";
        assert_eq!(read(file, None, &teams()).unwrap().missing_column(), Some(FileError::NoColumn(Column::Name)));
        let chosen = vec![Some(Column::Type), Some(Column::Name)];
        let sheet = read(file, Some(chosen), &teams()).unwrap();
        assert_eq!(sheet.missing_column(), None);
        assert_eq!(sheet.check(&nowhere).snapshot.assets[0].external_id, "server/srv-1");
        assert_eq!(read(file, Some(vec![None]), &teams()).unwrap_err(), FileError::WrongColumns);
        let twice = vec![Some(Column::Name), Some(Column::Name)];
        assert_eq!(read(file, Some(twice), &teams()).unwrap_err(), FileError::SameTwice(Column::Name));
    }

    #[test]
    fn a_good_file_is_a_complete_snapshot() {
        let file = "name,type,id,team,called_by,runs_on,technology,namespace\n\
                    app,Service,a-1,Payment,,,,shop\n\
                    db,database,a-2,,app,big-host,PostgreSQL,\n\
                    big-host,Server,,,,,,\n";
        let checked = sheet(file).check(&nowhere);
        assert_eq!(checked.problems, []);
        assert!(checked.snapshot.complete);
        let ids: Vec<&str> = checked.snapshot.assets.iter().map(|asset| asset.external_id.as_str()).collect();
        assert_eq!(ids, ["a-1", "a-2", "server/big-host"]);
        assert_eq!(checked.snapshot.assets[1].technology.as_deref(), Some("postgresql"));
        assert_eq!(AssetType::from_text(&checked.snapshot.assets[0].asset_type), AssetType::Known(KnownType::Service));
        let edges: Vec<(End, End, EdgeKind)> =
            checked.snapshot.edges.iter().map(|edge| (edge.from.clone(), edge.to.clone(), edge.kind)).collect();
        let here = |id: &str| End::Here(id.to_owned());
        assert_eq!(
            edges,
            [(here("a-1"), here("a-2"), EdgeKind::Calls), (here("a-2"), here("server/big-host"), EdgeKind::RunsOn)]
        );
    }

    #[test]
    fn semicolons_between_the_columns_work_too() {
        // Excel saves files like this where people write 1,5 and not 1.5. It puts quotes around a list.
        let commas = "name,type,called_by,address\napp,service,,\njob,service,,\ndb,database,app;job,192.0.2.1\n";
        let semicolons = "\u{feff}name;type;called_by;address\r\napp;service;;\r\njob;service;;\r\n\
            db;database;\"app;job\";192.0.2.1\r\n";
        assert_eq!(sheet(semicolons).columns, sheet(commas).columns);
        let (one, other) = (sheet(semicolons).check(&nowhere), sheet(commas).check(&nowhere));
        assert_eq!(one.problems, []);
        assert_eq!(one.snapshot.edges.len(), 2);
        assert_eq!(format!("{:?}", one.snapshot), format!("{:?}", other.snapshot));
    }

    #[test]
    fn the_first_row_says_what_is_between_the_columns() {
        let columns = |names: &str| -> Vec<String> {
            let file = format!("{names}\na\n");
            sheet(&file).columns.into_iter().map(|column| column.name).collect()
        };
        assert_eq!(columns("name,type,used by (a;b)"), ["name", "type", "used by (a;b)"]);
        assert_eq!(columns("name;type;ip, fqdn"), ["name", "type", "ip, fqdn"]);
        assert_eq!(columns("\"name; or, host\",type"), ["name; or, host", "type"]);
        assert_eq!(columns("\n\nname;type"), ["name", "type"]);
        assert_eq!(columns("name"), ["name"]);
    }

    /// People start from this file, and the README explains it.
    #[test]
    fn the_example_for_people_has_no_problem() {
        let file = include_str!("../../../../examples/order-system.csv");
        let teams = ["payment", "data", "platform"].map(str::to_owned).into();
        let checked = read(file.as_bytes(), None, &teams).unwrap().check(&nowhere);
        assert_eq!(checked.problems, []);
        assert_eq!(checked.snapshot.assets.len(), 8);
        for asset in &checked.snapshot.assets {
            let known = matches!(AssetType::from_text(&asset.asset_type), AssetType::Known(_));
            assert!(known, "{} is not in the list of types", asset.asset_type);
        }
        assert!(include_str!("../../../../README.md").contains(file), "the README shows another file");
    }

    #[test]
    fn a_bad_row_is_left_out_and_makes_the_snapshot_partial() {
        let file = "name,type,team\na,server,Payment\n,server,\nb,,\nc,server,Unknown team\na,server,\n";
        let checked = sheet(file).check(&nowhere);
        assert!(!checked.snapshot.complete);
        assert_eq!(checked.snapshot.assets.len(), 1);
        assert_eq!(
            problems(&checked),
            [
                (3, "There is no name"),
                (4, "There is no type"),
                (5, "There is no team called Unknown team"),
                (6, "Row 2 is the same asset"),
            ]
        );
    }

    #[test]
    fn references_look_in_the_file_first_and_then_elsewhere() {
        let other =
            AssetId::from("00000000-0000-0000-0000-000000000007".parse::<petak_core::ids::AssetId>().unwrap().0);
        let file = "name,type,id,called_by\napp,service,1,\ndb,database,2,app; far-away\n";
        let sheet = sheet(file);
        assert_eq!(sheet.unanswered(), ["far-away"]);
        // The other source has an `app` too, but nobody asks for it.
        let checked = sheet.check(&|_: &str| Found::One(other));
        assert_eq!(checked.problems, []);
        let from: Vec<&End> = checked.snapshot.edges.iter().map(|edge| &edge.from).collect();
        assert_eq!(from, [&End::Here("1".to_owned()), &End::Other(other)]);
    }

    #[test]
    fn never_picks_one_of_two_assets_with_the_same_name() {
        let file = "name,type,id,called_by\napp,service,1,\napp,service,2,\ndb,database,3,app\nq,queue,4,1\n";
        let checked = sheet(file).check(&nowhere);
        assert_eq!(problems(&checked), [(4, "Several assets are called app. Use an ID instead")]);
        assert_eq!(checked.snapshot.edges.len(), 1);
    }

    #[test]
    fn says_how_to_choose_between_several_elsewhere() {
        let file = "name,type,called_by\nvm,server,app\n";
        let checked = sheet(file).check(&|_: &str| Found::Several("app is in a and b".to_owned()));
        assert_eq!(problems(&checked), [(2, "app is in a and b")]);
        assert!(!checked.snapshot.complete);
    }

    #[test]
    fn a_row_that_points_to_a_bad_row_is_bad_too() {
        let file = "name,type,called_by\na,server,nobody\nb,server,a\nc,server,b\nd,server,\n";
        let checked = sheet(file).check(&nowhere);
        assert_eq!(
            problems(&checked),
            [
                (2, "There is no asset called nobody"),
                (3, "The row of a has a problem too"),
                (4, "The row of b has a problem too"),
            ]
        );
        assert_eq!(checked.snapshot.assets.len(), 1);
    }

    #[test]
    fn files_that_cannot_be_read() {
        let error = |file: &[u8]| read(file, None, &teams()).unwrap_err();
        assert_eq!(error(b""), FileError::Empty);
        assert_eq!(error(b"name,type\n"), FileError::Empty);
        assert_eq!(error(&[b'n', 0xff, 0xfe]), FileError::NotText);
        assert_eq!(error(&vec![b'a'; MOST_BYTES + 1]), FileError::TooLarge);
        let long = format!("name,type\n{}", "a,server\n".repeat(MOST_ROWS + 1));
        assert_eq!(error(long.as_bytes()), FileError::TooManyRows);
    }

    #[test]
    fn strange_text_is_only_text() {
        let file = "\u{feff}name,type\n\"=HYPERLINK(\"\"http://x\"\")\",server\n<script>,\"we,ird\"\n";
        let checked = sheet(file).check(&nowhere);
        assert_eq!(checked.snapshot.assets[0].name, "=HYPERLINK(\"http://x\")");
        assert_eq!(checked.snapshot.assets[1].name, "<script>");
        assert_eq!(checked.snapshot.assets[1].asset_type, "we,ird");
    }
}
