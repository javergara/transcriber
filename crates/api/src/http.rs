//! The door, which checks every request, and the JSON API.
use crate::ops::{self, GetRequest, JobRequest, ListRequest, Part, RecordRequest, TranscribeRequest};
use crate::{Answer, CLIENT, Refusal, State, tools};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State as Shared};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Extension, Json, Router};
use schemars::{JsonSchema, SchemaGenerator, generate::SchemaSettings};
use serde::Deserialize;
use serde_json::{Value, json};

/// Who a request says it's from. Only a claim: it's shown as such.
#[derive(Clone)]
pub struct Client(pub String);

pub fn client_of(headers: &HeaderMap) -> String {
    let said = headers.get(CLIENT).or(headers.get(header::USER_AGENT)).and_then(|v| v.to_str().ok()).unwrap_or("");
    let clean: String = said.chars().filter(|c| c.is_alphanumeric() || " -_./".contains(*c)).take(60).collect();
    if clean.trim().is_empty() { "?".into() } else { clean.trim().into() }
}

/// Takes as long whether the first letter is wrong or the last.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Lets in only programs on this Mac with the key. Pages in a browser always send their origin, or reach this server
/// by some other name: neither gets in, whatever key they bring.
async fn door(Shared(state): Shared<State>, mut request: Request, next: Next) -> Response {
    let headers = request.headers();
    let client = client_of(headers);
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    let ours = [format!("127.0.0.1:{}", state.port), format!("localhost:{}", state.port)];
    let key = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer "));
    let expected = state.key.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let refusal = if !ours.iter().any(|o| o == host) || headers.contains_key(header::ORIGIN) {
        Some(Refusal::new(403, "only programs on this Mac can connect"))
    } else if !key.is_some_and(|k| same(k, &expected)) {
        Some(Refusal::new(401, "the key is missing or wrong; it's in Transcriber's settings"))
    } else {
        None
    };
    let what = format!("{} {}", request.method(), request.uri().path());
    if let Some(refusal) = refusal {
        state.note(&client, what, false);
        return refusal.into_response();
    }
    // MCP requests are noted by their tool
    if request.uri().path() != "/mcp" {
        state.note(&client, what, true);
    }
    request.extensions_mut().insert(Client(client));
    next.run(request).await
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(json!({ "error": self.why }))).into_response()
    }
}

type Out<T> = Result<Json<T>, Refusal>;

fn out<T>(answer: Answer<T>) -> Out<T> {
    answer.map(Json)
}

pub fn router(state: State) -> Router {
    let api = Router::new()
        .route("/v1/transcripts", get(list))
        .route("/v1/transcripts/{id}", get(read))
        .route("/v1/transcripts/{id}", patch(rename))
        .route("/v1/transcripts/{id}/speakers/{number}", put(name_speaker))
        .route("/v1/transcripts/{id}/folder", put(move_to))
        .route("/v1/folders", get(folders))
        .route("/v1/jobs", post(transcribe))
        .route("/v1/jobs/{id}", get(job))
        .route("/v1/jobs/{id}", delete(cancel_job))
        .route("/v1/models", get(models))
        .route("/v1/sources", get(sources))
        .route("/v1/recording", post(record))
        .route("/v1/recording", delete(stop_recording))
        .route("/v1/openapi.json", get(|| async { Json(openapi()) }))
        .with_state(state.clone());
    api.nest_service("/mcp", tools::service(state.clone()))
        .fallback(|| async { Refusal::new(404, "there's nothing here; see /v1/openapi.json") })
        .layer(DefaultBodyLimit::max(1 << 20))
        .layer(from_fn_with_state(state, door))
}

async fn list(Shared(s): Shared<State>, Query(r): Query<ListRequest>) -> Out<ops::Listing> {
    out(s.ops.list(r).await)
}

async fn read(Shared(s): Shared<State>, Path(id): Path<String>, Query(part): Query<Part>) -> Out<ops::Page> {
    out(s.ops.get(GetRequest { id, part }).await)
}

#[derive(Deserialize, JsonSchema)]
struct Title {
    title: String,
}

async fn rename(Shared(s): Shared<State>, Path(id): Path<String>, Json(t): Json<Title>) -> Out<ops::Done> {
    out(s.ops.rename(ops::RenameRequest { id, title: t.title }).await)
}

#[derive(Deserialize, JsonSchema)]
struct Place {
    /// The name of one of the user's folders. Empty to take it out of the one it's in.
    folder: String,
}

async fn move_to(Shared(s): Shared<State>, Path(id): Path<String>, Json(p): Json<Place>) -> Out<ops::Done> {
    out(s.ops.move_to(ops::MoveRequest { id, folder: p.folder }).await)
}

async fn folders(Shared(s): Shared<State>) -> Out<ops::Folders> {
    out(s.ops.folders().await)
}

#[derive(Deserialize, JsonSchema)]
struct Name {
    name: String,
}

async fn name_speaker(
    Shared(s): Shared<State>,
    Path((id, speaker)): Path<(String, usize)>,
    Json(n): Json<Name>,
) -> Out<ops::Done> {
    out(s.ops.name_speaker(ops::NameRequest { id, speaker, name: n.name }).await)
}

async fn transcribe(
    Shared(s): Shared<State>,
    Extension(c): Extension<Client>,
    Json(r): Json<TranscribeRequest>,
) -> Out<ops::Job> {
    out(s.ops.transcribe(r, &c.0).await)
}

async fn job(Shared(s): Shared<State>, Path(id): Path<String>) -> Out<ops::Job> {
    out(s.ops.job(JobRequest { id }.id).await)
}

async fn cancel_job(Shared(s): Shared<State>, Path(id): Path<String>) -> Out<ops::Job> {
    out(s.ops.cancel_job(id).await)
}

async fn models(Shared(s): Shared<State>) -> Out<ops::Models> {
    out(s.ops.models().await)
}

async fn sources(Shared(s): Shared<State>) -> Out<ops::Sources> {
    out(s.ops.sources().await)
}

async fn record(
    Shared(s): Shared<State>,
    Extension(c): Extension<Client>,
    Json(r): Json<RecordRequest>,
) -> Out<ops::Recording> {
    out(s.ops.record(r, &c.0).await)
}

async fn stop_recording(Shared(s): Shared<State>) -> Out<ops::Recording> {
    out(s.ops.stop_recording().await)
}

/// The API described in OpenAPI 3.1, from the same types it uses.
pub fn openapi() -> Value {
    let mut g =
        SchemaSettings::draft2020_12().with(|s| s.definitions_path = "/components/schemas".into()).into_generator();
    let query = |g: &mut SchemaGenerator, schema: Value| -> Vec<Value> {
        let _ = g;
        let all = schema["properties"].as_object().cloned().unwrap_or_default();
        all.into_iter()
            .map(|(name, s)| json!({ "name": name, "in": "query", "description": s["description"], "schema": s }))
            .collect()
    };
    let in_path = |names: &[&str]| -> Vec<Value> {
        let one = |n: &&str| json!({ "name": n, "in": "path", "required": true, "schema": { "type": "string" } });
        names.iter().map(one).collect()
    };
    fn body<T: JsonSchema>(g: &mut SchemaGenerator) -> Value {
        json!({ "required": true, "content": { "application/json": { "schema": g.subschema_for::<T>() } } })
    }
    fn answer<T: JsonSchema>(g: &mut SchemaGenerator) -> Value {
        json!({
            "200": { "description": "Done", "content": { "application/json": { "schema": g.subschema_for::<T>() } } },
            "default": { "description": "Refused, with the reason in \"error\"" }
        })
    }
    let listing = query(&mut g, schemars::schema_for!(ListRequest).to_value());
    let part = query(&mut g, schemars::schema_for!(Part).to_value());
    let id = in_path(&["id"]);
    let reading = [id.clone(), part].concat();
    let paths = json!({
        "/v1/transcripts": { "get": {
            "summary": "List or search transcripts, newest first", "parameters": listing,
            "responses": answer::<ops::Listing>(&mut g) } },
        "/v1/transcripts/{id}": {
            "get": { "summary": "Read a transcript", "parameters": reading,
                "responses": answer::<ops::Page>(&mut g) },
            "patch": { "summary": "Change its title", "parameters": id, "requestBody": body::<Title>(&mut g),
                "responses": answer::<ops::Done>(&mut g) } },
        "/v1/transcripts/{id}/speakers/{number}": { "put": {
            "summary": "Name a speaker", "parameters": in_path(&["id", "number"]), "requestBody": body::<Name>(&mut g),
            "responses": answer::<ops::Done>(&mut g) } },
        "/v1/transcripts/{id}/folder": { "put": {
            "summary": "Put it in one of the user's folders, or out of any", "parameters": id,
            "requestBody": body::<Place>(&mut g), "responses": answer::<ops::Done>(&mut g) } },
        "/v1/folders": { "get": { "summary": "The user's folders", "responses": answer::<ops::Folders>(&mut g) } },
        "/v1/jobs": { "post": { "summary": "Transcribe a file on this Mac", "requestBody": body::<TranscribeRequest>(&mut g),
            "responses": answer::<ops::Job>(&mut g) } },
        "/v1/jobs/{id}": {
            "get": { "summary": "How a job goes", "parameters": id, "responses": answer::<ops::Job>(&mut g) },
            "delete": { "summary": "Cancel it", "parameters": id, "responses": answer::<ops::Job>(&mut g) } },
        "/v1/models": { "get": { "summary": "Speech models on this Mac", "responses": answer::<ops::Models>(&mut g) } },
        "/v1/sources": { "get": { "summary": "Microphones and apps", "responses": answer::<ops::Sources>(&mut g) } },
        "/v1/recording": {
            "post": { "summary": "Record, if the user says yes on screen (60 s to answer)",
                "description": "If the user is in a call, recording its app or the whole system records their own voice too, unless they turned that off in the settings. One browser tab can't be started from here.",
                "requestBody": body::<RecordRequest>(&mut g), "responses": answer::<ops::Recording>(&mut g) },
            "delete": { "summary": "Stop the recording a program started", "responses": answer::<ops::Recording>(&mut g) } },
    });
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Transcriber", "version": env!("CARGO_PKG_VERSION"), "description": ops::CAUTION },
        "servers": [{ "url": format!("http://127.0.0.1:{}", crate::PORT) }],
        "security": [{ "key": [] }],
        "paths": paths,
        "components": {
            "securitySchemes": { "key": { "type": "http", "scheme": "bearer" } },
            "schemas": g.take_definitions(true)
        }
    })
}
