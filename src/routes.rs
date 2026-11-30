use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::store::{Todo, TodoPatch, TodoStore};

pub type SharedStore = Arc<TodoStore>;

pub fn router(store: SharedStore) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/todos", get(list_todos).post(create_todo))
        .route(
            "/todos/{id}",
            get(get_todo).patch(update_todo).delete(delete_todo),
        )
        .with_state(store)
}

#[derive(Debug, Deserialize)]
struct CreateTodo {
    title: String,
}

#[derive(Debug, Deserialize)]
struct UpdateTodo {
    title: Option<String>,
    done: Option<bool>,
}

async fn health() -> &'static str {
    "ok"
}

async fn list_todos(State(store): State<SharedStore>) -> Json<Vec<Todo>> {
    Json(store.list())
}

async fn create_todo(
    State(store): State<SharedStore>,
    Json(body): Json<CreateTodo>,
) -> Result<(StatusCode, Json<Todo>), AppError> {
    let title = validate_title(body.title)?;
    Ok((StatusCode::CREATED, Json(store.create(title))))
}

async fn get_todo(
    State(store): State<SharedStore>,
    Path(id): Path<u64>,
) -> Result<Json<Todo>, AppError> {
    store.get(id).map(Json).ok_or(AppError::NotFound(id))
}

async fn update_todo(
    State(store): State<SharedStore>,
    Path(id): Path<u64>,
    Json(body): Json<UpdateTodo>,
) -> Result<Json<Todo>, AppError> {
    // Option<Result<T, E>> -> Result<Option<T>, E>: validate the title only when one was sent.
    let title = body.title.map(validate_title).transpose()?;
    let patch = TodoPatch {
        title,
        done: body.done,
    };
    store
        .update(id, patch)
        .map(Json)
        .ok_or(AppError::NotFound(id))
}

async fn delete_todo(
    State(store): State<SharedStore>,
    Path(id): Path<u64>,
) -> Result<StatusCode, AppError> {
    store
        .delete(id)
        .map(|_| StatusCode::NO_CONTENT)
        .ok_or(AppError::NotFound(id))
}

fn validate_title(raw: String) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::EmptyTitle);
    }
    Ok(trimmed.to_owned())
}

#[derive(Debug)]
enum AppError {
    NotFound(u64),
    EmptyTitle,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

/// Lets handlers return `Result<_, AppError>`: axum turns the error into an HTTP response.
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::NotFound(id) => (StatusCode::NOT_FOUND, format!("todo {id} not found")),
            AppError::EmptyTitle => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "title must not be empty".to_owned(),
            ),
        };
        (status, Json(ErrorBody { error: message })).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use axum::body::{Body, Bytes};
    use axum::http::{Request, header};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    fn app() -> Router {
        router(Arc::new(TodoStore::default()))
    }

    fn empty_request(method: &str, uri: &str) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("valid request")
    }

    fn json_request(method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("valid request")
    }

    /// Sends one request through the router without opening a socket.
    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Bytes) {
        let response = app.clone().oneshot(request).await.expect("infallible");
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .expect("readable body")
            .to_bytes();
        (status, body)
    }

    fn to_json(body: &Bytes) -> Value {
        serde_json::from_slice(body).expect("JSON body")
    }

    async fn create(app: &Router, title: &str) {
        let request = json_request("POST", "/todos", json!({ "title": title }));
        let (status, _) = send(app, request).await;
        assert_eq!(status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn health_returns_ok() {
        let (status, body) = send(&app(), empty_request("GET", "/health")).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "ok");
    }

    #[tokio::test]
    async fn create_then_get_returns_the_todo() {
        let app = app();

        let (status, body) = send(
            &app,
            json_request("POST", "/todos", json!({ "title": "  learn Rust  " })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let expected = json!({ "id": 1, "title": "learn Rust", "done": false });
        assert_eq!(to_json(&body), expected);

        let (status, body) = send(&app, empty_request("GET", "/todos/1")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(to_json(&body), expected);
    }

    #[tokio::test]
    async fn create_rejects_blank_title() {
        let (status, body) = send(
            &app(),
            json_request("POST", "/todos", json!({ "title": "   " })),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            to_json(&body),
            json!({ "error": "title must not be empty" })
        );
    }

    #[tokio::test]
    async fn list_returns_todos_in_creation_order() {
        let app = app();
        create(&app, "first").await;
        create(&app, "second").await;

        let (status, body) = send(&app, empty_request("GET", "/todos")).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            to_json(&body),
            json!([
                { "id": 1, "title": "first", "done": false },
                { "id": 2, "title": "second", "done": false },
            ])
        );
    }

    #[tokio::test]
    async fn patch_updates_only_given_fields() {
        let app = app();
        create(&app, "ship it").await;

        let (status, body) = send(
            &app,
            json_request("PATCH", "/todos/1", json!({ "done": true })),
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            to_json(&body),
            json!({ "id": 1, "title": "ship it", "done": true })
        );
    }

    #[tokio::test]
    async fn delete_removes_the_todo() {
        let app = app();
        create(&app, "gone soon").await;

        let (status, body) = send(&app, empty_request("DELETE", "/todos/1")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(body.is_empty());

        let (status, _) = send(&app, empty_request("GET", "/todos/1")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unknown_id_returns_not_found() {
        let app = app();
        let requests = [
            empty_request("GET", "/todos/7"),
            json_request("PATCH", "/todos/7", json!({ "done": true })),
            empty_request("DELETE", "/todos/7"),
        ];

        for request in requests {
            let (status, body) = send(&app, request).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(to_json(&body), json!({ "error": "todo 7 not found" }));
        }
    }
}
