//! Language Server Protocol server for Vela (`vela-lsp`).

mod analysis;
mod line_index;
mod server;

#[tokio::main]
async fn main() {
    server::run().await;
}

#[cfg(test)]
mod tests;
