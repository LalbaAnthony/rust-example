mod routes;
mod store;

use std::env;
use std::error::Error;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use tokio::net::TcpListener;

use crate::store::TodoStore;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let port = read_port()?;
    let app = routes::router(Arc::new(TodoStore::default()));

    let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
    let listener = TcpListener::bind(addr).await?;
    println!("listening on {addr}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    println!("shut down");
    Ok(())
}

fn read_port() -> Result<u16, Box<dyn Error>> {
    let raw = env::var("PORT").map_err(|err| format!("cannot read PORT: {err}"))?;
    let port = raw
        .parse()
        .map_err(|err| format!("PORT={raw:?} is not a valid port: {err}"))?;
    Ok(port)
}

/// Resolves on Ctrl+C or SIGTERM (what `docker stop` sends), letting in-flight requests finish.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            eprintln!("cannot listen for Ctrl+C: {err}");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};

        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(err) => {
                eprintln!("cannot listen for SIGTERM: {err}");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
