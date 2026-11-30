# todo-api

Rust learning project: a small in-memory todo REST API built with axum and tokio.

## Quick start

Requires Docker with Compose v2.22 or later. First run: `cp .env.example .env`.

```bash
docker compose --profile dev up --build --watch
```

The API listens on `http://localhost:3000` (`APP_PORT` in `.env`). Editing a file under `src/` recompiles and restarts the server inside the container. Todos live in memory and are lost on restart.

## API

| Method | Path          | Body                                            | Success                          |
| ------ | ------------- | ----------------------------------------------- | -------------------------------- |
| GET    | `/health`     |                                                 | 200, `ok`                        |
| GET    | `/todos`      |                                                 | 200, array of todos sorted by id |
| POST   | `/todos`      | `{"title": "..."}`                              | 201, the created todo            |
| GET    | `/todos/{id}` |                                                 | 200, the todo                    |
| PATCH  | `/todos/{id}` | `{"title": "...", "done": true}`, both optional | 200, the updated todo            |
| DELETE | `/todos/{id}` |                                                 | 204                              |

Application errors are JSON `{"error": "..."}`: 404 for an unknown id, 422 for a blank title. Malformed JSON, a missing `Content-Type` and a non-numeric id get axum's default plain-text rejections.

```bash
curl -X POST localhost:3000/todos -H 'Content-Type: application/json' -d '{"title":"learn Rust"}'
curl localhost:3000/todos
curl -X PATCH localhost:3000/todos/1 -H 'Content-Type: application/json' -d '{"done":true}'
curl -X DELETE localhost:3000/todos/1
```

In Windows PowerShell, call `curl.exe`: `curl` is an alias of `Invoke-WebRequest` there.

## Tests and lint

No Rust toolchain is needed on the host. With the dev stack running:

```bash
docker compose --profile dev exec app-dev cargo test
docker compose --profile dev exec app-dev cargo clippy --all-targets -- -D warnings
docker compose --profile dev exec app-dev cargo fmt --check
```

`develop.watch` syncs files from the host to the container only, so anything a command writes inside the container (`cargo fmt`, `cargo add`) never reaches the host. Run those with the project mounted instead:

```bash
docker compose --profile dev run --rm -v "${PWD}:/app" app-dev cargo fmt
docker compose --profile dev run --rm -v "${PWD}:/app" app-dev cargo add <crate>
```

## Production image

```bash
docker compose --profile prod build
docker compose --profile prod up -d
```

`Dockerfile.prod` compiles a static musl binary and ships it alone on `alpine:3.24`, running as a non-root user. The image is tagged `${IMAGE_REGISTRY}/todo-api-app:${IMAGE_TAG}` from `.env`.

## Where to look

- `src/main.rs`: entry point, `#[tokio::main]`, configuration read into a `Result` and propagated with `?`, graceful shutdown with `tokio::select!`.
- `src/store.rs`: the `Todo` struct, methods returning `Option`, state shared through `Arc` behind a `std::sync::Mutex`, a `MutexGuard` lifetime, unit tests.
- `src/routes.rs`: axum router and handlers, extractors (`State`, `Path`, `Json`), an error enum implementing the `IntoResponse` trait, `Option::transpose`, handler tests that call the router in memory with `tower::ServiceExt::oneshot`.
