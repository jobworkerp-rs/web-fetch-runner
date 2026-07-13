pub fn build_plugin_runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|error| format!("failed to build plugin tokio runtime: {error}"))
}

#[cfg(test)]
mod tests {
    use super::build_plugin_runtime;

    #[test]
    fn builds_plugin_runtime() {
        assert!(build_plugin_runtime().is_ok());
    }
}
