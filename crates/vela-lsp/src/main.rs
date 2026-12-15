//! Language Server Protocol server for Vela (`vela-lsp`).

mod analysis;
mod features;
mod server;
mod workspace;

#[tokio::main]
async fn main() {
    server::run().await;
}

#[cfg(test)]
mod tests;
