//! A board through GitHub's graph interface: its shape (fields and their options, with their ids)
//! read over every page and kept for an hour; a row written by adding the issue to the board
//! (which answers the row it already has) and setting each value by its option's id, every name
//! matched before anything is written and read again from a fresh shape when the kept one lacks
//! it; the rows read with their values; who last moved a row's status; and whether a token can
//! read a repository, which GitHub answers by showing it or by answering that it is not there.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime};

use yw_app::ports::{BoardCatalog, BoardField, BoardRow, BoardShape, IssueAt, Read, TrackerError};
use yw_app::tracker_token::TrackerToken;
use yw_domain::member::ExternalLogin;
use yw_domain::settings::{Board, BoardOwnerType};
use yw_domain::tracker::{
    OfferedField, OptionMatch, RowProjection, STATUS_FIELD, TrackerRepo, match_field, match_option,
};

use crate::GitHubTracker;
use crate::transport::{Call, Effect, Found, decode_value, unexpected};

/// The status GitHub answers a read of a repository the token cannot see with, whether it is
/// private or not there at all.
const NOT_FOUND: u16 = 404;

/// How long a board's shape is kept before it is read again.
const KEPT_FOR: Duration = Duration::hours(1);

/// How many status changes of an issue are read to find the newest on a board.
const STATUS_CHANGES: u32 = 50;

/// A field of a board, with the ids its writes name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CatalogField {
    id: String,
    name: String,
    data_type: String,
    option_ids: Vec<String>,
    option_names: Vec<String>,
}

/// A board's shape, with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Catalog {
    project: String,
    fields: Vec<CatalogField>,
}

/// A shape, and when it was read.
#[derive(Debug, Clone)]
pub(crate) struct CachedCatalog {
    read_at: OffsetDateTime,
    catalog: Catalog,
}

/// The root of the graph a board lies under, by the kind of account that owns it.
const fn owner_root(owner: BoardOwnerType) -> &'static str {
    match owner {
        BoardOwnerType::Organization => "organization",
        BoardOwnerType::User => "user",
    }
}

fn catalog_query(owner: BoardOwnerType) -> String {
    format!(
        "query BoardCatalog($owner: String!, $number: Int!, $cursor: String) {{
  owner: {root}(login: $owner) {{
    projectV2(number: $number) {{
      id
      fields(first: 100, after: $cursor) {{
        pageInfo {{ hasNextPage endCursor }}
        nodes {{
          ... on ProjectV2FieldCommon {{ id name dataType }}
          ... on ProjectV2SingleSelectField {{ options {{ id name }} }}
        }}
      }}
    }}
  }}
}}",
        root = owner_root(owner)
    )
}

fn rows_query(owner: BoardOwnerType) -> String {
    format!(
        "query BoardRows($owner: String!, $number: Int!, $cursor: String) {{
  owner: {root}(login: $owner) {{
    projectV2(number: $number) {{
      items(first: 100, after: $cursor) {{
        pageInfo {{ hasNextPage endCursor }}
        nodes {{
          content {{
            __typename
            ... on Issue {{ number state repository {{ nameWithOwner }} }}
          }}
          fieldValues(first: 100) {{
            pageInfo {{ hasNextPage }}
            nodes {{
              ... on ProjectV2ItemFieldSingleSelectValue {{ name field {{ ... on ProjectV2FieldCommon {{ name }} }} }}
              ... on ProjectV2ItemFieldTextValue {{ text field {{ ... on ProjectV2FieldCommon {{ name }} }} }}
            }}
          }}
        }}
      }}
    }}
  }}
}}",
        root = owner_root(owner)
    )
}

const ISSUE_ID_QUERY: &str = "query IssueId($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { issue(number: $number) { id } }
}";

const ADD_ROW_MUTATION: &str = "mutation AddRow($project: ID!, $content: ID!) {
  addProjectV2ItemById(input: { projectId: $project, contentId: $content }) { item { id } }
}";

const STATUS_ACTOR_QUERY: &str =
    "query StatusActor($owner: String!, $name: String!, $number: Int!, $last: Int!) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      timelineItems(last: $last, itemTypes: [PROJECT_V2_ITEM_STATUS_CHANGED_EVENT]) {
        nodes {
          __typename
          ... on ProjectV2ItemStatusChangedEvent { createdAt actor { login } project { number } }
        }
      }
    }
  }
}";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

impl PageInfo {
    /// Where the next page starts; `None` after the last. A page that promises another and names
    /// no start is refused, as reading on would loop.
    fn next(&self) -> Result<Option<String>, TrackerError> {
        match (self.has_next_page, &self.end_cursor) {
            (false, _) => Ok(None),
            (true, Some(cursor)) => Ok(Some(cursor.clone())),
            (true, None) => Err(unexpected("a page that promises another without its start")),
        }
    }
}

#[derive(Debug, Deserialize)]
struct OwnerOf<T> {
    owner: Option<ProjectOf<T>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectOf<T> {
    project_v2: Option<T>,
}

#[derive(Debug, Deserialize)]
struct WireProject {
    id: String,
    fields: Connection<WireField>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Connection<T> {
    page_info: PageInfo,
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<T>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireField {
    id: Option<String>,
    name: Option<String>,
    data_type: Option<String>,
    #[serde(default)]
    options: Vec<WireOption>,
}

#[derive(Debug, Deserialize)]
struct WireOption {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct WireItems {
    items: Connection<WireItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireItem {
    content: Option<WireContent>,
    field_values: Option<WireValues>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireContent {
    #[serde(rename = "__typename")]
    typename: String,
    number: Option<u64>,
    state: Option<String>,
    repository: Option<WireRepository>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRepository {
    name_with_owner: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireValues {
    page_info: WireMore,
    #[serde(default)]
    nodes: Vec<Option<WireValue>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireMore {
    has_next_page: bool,
}

#[derive(Debug, Deserialize)]
struct WireValue {
    name: Option<String>,
    text: Option<String>,
    field: Option<WireFieldName>,
}

#[derive(Debug, Deserialize)]
struct WireFieldName {
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireIssueId {
    repository: Option<WireIssueIdRepo>,
}

#[derive(Debug, Deserialize)]
struct WireIssueIdRepo {
    issue: Option<WireNode>,
}

#[derive(Debug, Deserialize)]
struct WireNode {
    id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireAdded {
    add_project_v2_item_by_id: Option<WireAddedItem>,
}

#[derive(Debug, Deserialize)]
struct WireAddedItem {
    item: Option<WireNode>,
}

#[derive(Debug, Deserialize)]
struct WireTimeline {
    repository: Option<WireTimelineRepo>,
}

#[derive(Debug, Deserialize)]
struct WireTimelineRepo {
    issue: Option<WireTimelineIssue>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTimelineIssue {
    timeline_items: WireTimelineItems,
}

#[derive(Debug, Deserialize)]
struct WireTimelineItems {
    #[serde(default)]
    nodes: Vec<Option<WireStatusChange>>,
}

#[derive(Debug, Deserialize)]
struct WireStatusChange {
    actor: Option<WireActor>,
    project: Option<WireProjectNumber>,
}

#[derive(Debug, Deserialize)]
struct WireActor {
    login: String,
}

#[derive(Debug, Deserialize)]
struct WireProjectNumber {
    number: u64,
}

/// One value a row's write sets.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Written {
    /// The option of this id.
    Option { field: String, option: String },
    /// This text.
    Text { field: String, text: String },
    /// No value.
    Clear { field: String },
}

/// The variables that name a repository's issue.
pub(crate) fn issue_variables(issue: &IssueAt) -> Value {
    let (owner, name) = issue
        .repo
        .as_str()
        .split_once('/')
        .unwrap_or((issue.repo.as_str(), ""));
    json!({ "owner": owner, "name": name, "number": issue.number.get() })
}

/// The key a board's shape is kept under.
fn board_key(board: &Board) -> String {
    format!(
        "{}/{}/{}",
        board.owner_type.key(),
        board.owner.as_str().to_lowercase(),
        board.number
    )
}

impl Catalog {
    fn offered(&self) -> Vec<OfferedField<'_>> {
        self.fields
            .iter()
            .map(|field| OfferedField {
                name: &field.name,
                options: &field.option_names,
            })
            .collect()
    }

    fn field(&self, name: &str) -> Option<&CatalogField> {
        let offered = self.offered();
        let found = match_field(&offered, name)?.name;
        self.fields.iter().find(|field| field.name == found)
    }

    /// The values `row` sets on this board, or why the board does not offer one of them.
    fn values_of(&self, row: &RowProjection) -> Result<Vec<Written>, String> {
        let mut values = Vec::new();
        if let Some(column) = &row.column {
            let status = self
                .field(STATUS_FIELD)
                .ok_or_else(|| format!("the board has no field '{STATUS_FIELD}'"))?;
            values.push(option_of(status, column.as_str())?);
        }
        for (name, value) in &row.fields {
            let field = self.field(name.as_str()).ok_or_else(|| {
                let names: Vec<&str> = self
                    .fields
                    .iter()
                    .map(|field| field.name.as_str())
                    .collect();
                format!(
                    "the board has no field '{}'; it has {}",
                    name.as_str(),
                    names.join(", ")
                )
            })?;
            values.push(match value {
                None => Written::Clear {
                    field: field.id.clone(),
                },
                Some(value) if !field.option_names.is_empty() => option_of(field, value)?,
                Some(value) if field.data_type == "TEXT" => Written::Text {
                    field: field.id.clone(),
                    text: value.clone(),
                },
                Some(_) => {
                    return Err(format!(
                        "the board's field '{}' takes neither an option nor a text",
                        field.name
                    ));
                }
            });
        }
        Ok(values)
    }
}

/// The option of `field` that `wanted` stands for, or why none does.
fn option_of(field: &CatalogField, wanted: &str) -> Result<Written, String> {
    match match_option(&field.option_names, wanted) {
        OptionMatch::Found(name) => field
            .option_names
            .iter()
            .position(|option| option == name)
            .and_then(|at| field.option_ids.get(at))
            .map(|option| Written::Option {
                field: field.id.clone(),
                option: option.clone(),
            })
            .ok_or_else(|| {
                format!(
                    "the board's field '{}' lost its option '{name}'",
                    field.name
                )
            }),
        OptionMatch::Several(begun) => Err(format!(
            "'{wanted}' begins several options of the board's field '{}': {}",
            field.name,
            begun.join(", ")
        )),
        OptionMatch::Missing => Err(format!(
            "the board's field '{}' offers no option '{wanted}'; it offers {}",
            field.name,
            field.option_names.join(", ")
        )),
    }
}

/// The mutation that sets `values` on a row, and its variables.
fn set_mutation(project: &str, item: &str, values: &[Written]) -> (String, Value) {
    let mut declared = vec!["$project: ID!".to_owned(), "$item: ID!".to_owned()];
    let mut parts = Vec::new();
    let mut variables = Map::new();
    variables.insert("project".to_owned(), json!(project));
    variables.insert("item".to_owned(), json!(item));
    for (at, value) in values.iter().enumerate() {
        let field = format!("field{at}");
        declared.push(format!("${field}: ID!"));
        let (name, call) = match value {
            Written::Option { field: id, option } => {
                declared.push(format!("$option{at}: String!"));
                variables.insert(format!("option{at}"), json!(option));
                (
                    id,
                    format!(
                        "updateProjectV2ItemFieldValue(input: {{ projectId: $project, itemId: $item, fieldId: ${field}, value: {{ singleSelectOptionId: $option{at} }} }})"
                    ),
                )
            }
            Written::Text { field: id, text } => {
                declared.push(format!("$text{at}: String!"));
                variables.insert(format!("text{at}"), json!(text));
                (
                    id,
                    format!(
                        "updateProjectV2ItemFieldValue(input: {{ projectId: $project, itemId: $item, fieldId: ${field}, value: {{ text: $text{at} }} }})"
                    ),
                )
            }
            Written::Clear { field: id } => (
                id,
                format!(
                    "clearProjectV2ItemFieldValue(input: {{ projectId: $project, itemId: $item, fieldId: ${field} }})"
                ),
            ),
        };
        variables.insert(field, json!(name));
        parts.push(format!("  f{at}: {call} {{ projectV2Item {{ id }} }}"));
    }
    let query = format!(
        "mutation SetRow({}) {{\n{}\n}}",
        declared.join(", "),
        parts.join("\n")
    );
    (query, Value::Object(variables))
}

impl GitHubTracker {
    /// The shape of `board`: the kept one while it is younger than an hour, unless `fresh` asks
    /// for a new read.
    async fn catalog(
        &self,
        token: &TrackerToken,
        board: &Board,
        fresh: bool,
    ) -> Result<Catalog, TrackerError> {
        let key = board_key(board);
        let now = self.clock.now();
        if !fresh {
            let kept = self
                .catalogs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&key)
                .filter(|kept| now - kept.read_at < KEPT_FOR)
                .map(|kept| kept.catalog.clone());
            if let Some(catalog) = kept {
                return Ok(catalog);
            }
        }
        let catalog = self.read_catalog(token, board).await?;
        self.catalogs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                key,
                CachedCatalog {
                    read_at: now,
                    catalog: catalog.clone(),
                },
            );
        Ok(catalog)
    }

    /// The shape of `board`, read over every page of its fields.
    async fn read_catalog(
        &self,
        token: &TrackerToken,
        board: &Board,
    ) -> Result<Catalog, TrackerError> {
        let query = catalog_query(board.owner_type);
        let mut cursor: Option<String> = None;
        let mut fields = Vec::new();
        let project = loop {
            let variables =
                json!({ "owner": board.owner.as_str(), "number": board.number, "cursor": cursor });
            let (data, _) = self
                .transport
                .graph(token, &query, variables, Effect::Read)
                .await?;
            let page: OwnerOf<WireProject> = decode_value(data, "a board's fields")?;
            let found = page
                .owner
                .and_then(|owner| owner.project_v2)
                .ok_or_else(|| TrackerError::Refused {
                    reason: format!(
                        "board {} of {} cannot be reached with this token",
                        board.number,
                        board.owner.as_str()
                    ),
                })?;
            for field in found.fields.nodes.into_iter().flatten() {
                let (Some(id), Some(name)) = (field.id, field.name) else {
                    continue;
                };
                fields.push(CatalogField {
                    id,
                    name,
                    data_type: field.data_type.unwrap_or_default(),
                    option_ids: field
                        .options
                        .iter()
                        .map(|option| option.id.clone())
                        .collect(),
                    option_names: field
                        .options
                        .into_iter()
                        .map(|option| option.name)
                        .collect(),
                });
            }
            cursor = found.fields.page_info.next()?;
            if cursor.is_none() {
                break found.id;
            }
        };
        Ok(Catalog { project, fields })
    }

    /// Writes the row of `issue` on `board` as `row` says.
    pub(crate) async fn write_row(
        &self,
        token: &TrackerToken,
        board: &Board,
        issue: &IssueAt,
        row: &RowProjection,
    ) -> Result<Read<()>, TrackerError> {
        let mut catalog = self.catalog(token, board, false).await?;
        let values = match catalog.values_of(row) {
            Ok(values) => values,
            Err(_) => {
                catalog = self.catalog(token, board, true).await?;
                catalog
                    .values_of(row)
                    .map_err(|reason| TrackerError::Refused { reason })?
            }
        };
        let (data, _) = self
            .transport
            .graph(token, ISSUE_ID_QUERY, issue_variables(issue), Effect::Read)
            .await?;
        let found: WireIssueId = decode_value(data, "an issue's id")?;
        let content = found
            .repository
            .and_then(|repository| repository.issue)
            .ok_or_else(|| TrackerError::Refused {
                reason: format!(
                    "{}#{} is no issue: a pull request, or a number with nothing behind it",
                    issue.repo, issue.number
                ),
            })?
            .id;
        let (data, allowance) = self
            .transport
            .graph(
                token,
                ADD_ROW_MUTATION,
                json!({ "project": catalog.project, "content": content }),
                Effect::Write,
            )
            .await?;
        let added: WireAdded = decode_value(data, "a board's row")?;
        let item = added
            .add_project_v2_item_by_id
            .and_then(|added| added.item)
            .ok_or_else(|| unexpected("a board's row"))?
            .id;
        if values.is_empty() {
            return Ok(Read {
                value: (),
                allowance,
            });
        }
        let (query, variables) = set_mutation(&catalog.project, &item, &values);
        let (_, allowance) = self
            .transport
            .graph(token, &query, variables, Effect::Write)
            .await?;
        Ok(Read {
            value: (),
            allowance,
        })
    }

    /// Every row of `board` that holds an issue, with its values.
    pub(crate) async fn read_rows(
        &self,
        token: &TrackerToken,
        board: &Board,
    ) -> Result<Read<Vec<BoardRow>>, TrackerError> {
        let query = rows_query(board.owner_type);
        let mut cursor: Option<String> = None;
        let mut rows = Vec::new();
        let allowance = loop {
            let variables =
                json!({ "owner": board.owner.as_str(), "number": board.number, "cursor": cursor });
            let (data, spent) = self
                .transport
                .graph(token, &query, variables, Effect::Read)
                .await?;
            let page: OwnerOf<WireItems> = decode_value(data, "a board's rows")?;
            let items = page
                .owner
                .and_then(|owner| owner.project_v2)
                .ok_or_else(|| TrackerError::Refused {
                    reason: format!(
                        "board {} of {} cannot be reached with this token",
                        board.number,
                        board.owner.as_str()
                    ),
                })?
                .items;
            for item in items.nodes.into_iter().flatten() {
                if let Some(row) = row_of(item)? {
                    rows.push(row);
                }
            }
            cursor = items.page_info.next()?;
            if cursor.is_none() {
                break spent;
            }
        };
        Ok(Read {
            value: rows,
            allowance,
        })
    }

    /// Who last moved the row of `issue` on `board`: the actor of the newest of its last status
    /// changes that names this board; a change that names no board is not taken for this one.
    pub(crate) async fn read_status_actor(
        &self,
        token: &TrackerToken,
        board: &Board,
        issue: &IssueAt,
    ) -> Result<Read<Option<ExternalLogin>>, TrackerError> {
        let mut variables = issue_variables(issue);
        variables["last"] = json!(STATUS_CHANGES);
        let (data, allowance) = self
            .transport
            .graph(token, STATUS_ACTOR_QUERY, variables, Effect::Read)
            .await?;
        let timeline: WireTimeline = decode_value(data, "an issue's timeline")?;
        let newest = timeline
            .repository
            .and_then(|repository| repository.issue)
            .map(|issue| issue.timeline_items.nodes)
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .rfind(|change| {
                change
                    .project
                    .as_ref()
                    .is_some_and(|project| project.number == board.number)
            });
        Ok(Read {
            value: newest
                .and_then(|change| change.actor)
                .and_then(|actor| ExternalLogin::parse(&actor.login).ok()),
            allowance,
        })
    }
}

/// The row `item` is, when it holds an issue.
///
/// # Errors
/// [`TrackerError::Refused`] for a row with more values than one answer carries: reading part of
/// them would hide a value yw writes.
fn row_of(item: WireItem) -> Result<Option<BoardRow>, TrackerError> {
    let Some(content) = item.content else {
        return Ok(None);
    };
    if content.typename != "Issue" {
        return Ok(None);
    }
    let (Some(number), Some(repository)) = (content.number, content.repository) else {
        return Ok(None);
    };
    let (Ok(repo), Ok(number)) = (
        TrackerRepo::parse(&repository.name_with_owner),
        yw_domain::tracker::IssueNumber::new(number),
    ) else {
        return Ok(None);
    };
    let values = item.field_values.map(|values| {
        if values.page_info.has_next_page {
            return Err(TrackerError::Refused {
                reason: format!(
                    "the board row of {repo}#{number} shows more values than one answer carries"
                ),
            });
        }
        Ok(values
            .nodes
            .into_iter()
            .flatten()
            .filter_map(|value| {
                let field = value.field?.name?;
                let shown = value.name.or(value.text)?;
                Some((field, shown))
            })
            .collect::<Vec<_>>())
    });
    let values = values.transpose()?.unwrap_or_default();
    Ok(Some(BoardRow {
        repo,
        number,
        closed: content.state.as_deref() == Some("CLOSED"),
        values,
    }))
}

#[async_trait]
impl BoardCatalog for GitHubTracker {
    async fn board(&self, token: &TrackerToken, board: &Board) -> Result<BoardShape, TrackerError> {
        let catalog = self.catalog(token, board, true).await?;
        Ok(BoardShape {
            fields: catalog
                .fields
                .into_iter()
                .map(|field| BoardField {
                    name: field.name,
                    options: field.option_names,
                })
                .collect(),
        })
    }

    async fn can_read(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
    ) -> Result<bool, TrackerError> {
        let call = Call::read(self.transport.url(&format!("/repos/{repo}"), &[]));
        match self
            .transport
            .fetch_or_absent(token, call, &[NOT_FOUND])
            .await?
        {
            Found::There(_) => Ok(true),
            Found::Absent(_) => Ok(false),
        }
    }
}
