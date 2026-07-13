use std::future::Future;

pub async fn run_with_cancellation<T, Operation, Cancellation>(
    operation: Operation,
    cancellation: Option<Cancellation>,
) -> Result<T, String>
where
    Operation: Future<Output = Result<T, String>>,
    Cancellation: Future<Output = ()>,
{
    match cancellation {
        Some(cancellation) => {
            tokio::select! {
                // Prefer an already-visible cancellation over starting more work.
                biased;
                () = cancellation => Err("cancelled".to_string()),
                result = operation => result,
            }
        }
        None => operation.await,
    }
}

#[cfg(test)]
mod tests {
    use super::run_with_cancellation;
    use std::future::{pending, ready};
    use std::time::Duration;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn returns_operation_result_without_cancellation_future() {
        let result = run_with_cancellation(
            async { Ok::<_, String>(42) },
            None::<std::future::Pending<()>>,
        )
        .await;

        assert_eq!(result, Ok(42));
    }

    #[tokio::test]
    async fn preserves_operation_error() {
        let result = run_with_cancellation(
            async { Err::<(), _>("operation failed".to_string()) },
            Some(pending()),
        )
        .await;

        assert_eq!(result, Err("operation failed".to_string()));
    }

    #[tokio::test]
    async fn returns_cancelled_when_already_cancelled() {
        let result = run_with_cancellation(pending::<Result<(), String>>(), Some(ready(()))).await;

        assert_eq!(result, Err("cancelled".to_string()));
    }

    #[tokio::test]
    async fn observes_cancellation_after_operation_starts() {
        let (started_tx, started_rx) = oneshot::channel();
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let operation = async move {
            started_tx.send(()).unwrap();
            pending::<Result<(), String>>().await
        };

        let task = tokio::spawn(async move {
            run_with_cancellation(
                operation,
                Some(async move {
                    cancel_rx.await.unwrap();
                }),
            )
            .await
        });
        started_rx.await.unwrap();
        cancel_tx.send(()).unwrap();

        let result = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("cancellation should complete promptly")
            .unwrap();
        assert_eq!(result, Err("cancelled".to_string()));
    }
}
