use anyhow::Result;
use gpu_native::inputs;
use sqlx::{
    postgres::{PgConnectOptions, PgSslMode},
    Connection,
};

pub async fn current_snapshot(
    host: &str,
    port: u16,
    password: &str,
    epoch: uuid::Uuid,
) -> Result<inputs::DatabaseSnapshot> {
    use gpu_control::db::{self, Table};
    let options = PgConnectOptions::new()
        .host(host)
        .port(port)
        .database("gpu_demo")
        .username("gpu_reader")
        .password(password)
        .ssl_mode(PgSslMode::Disable);
    let mut connection = sqlx::PgConnection::connect_with(&options).await?;
    let mut tx = connection.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let snapshot = inputs::DatabaseSnapshot {
        epoch,
        configuration: db::configuration(&mut tx).await?,
        settings: db::rows::<gpu_contracts::Settings>(&mut tx, Table::Settings)
            .await?
            .into_iter()
            .map(|row| (row.gpu_id, row))
            .collect(),
        plan: db::plan(&mut tx).await?,
    };
    tx.commit().await?;
    connection.close().await?;
    Ok(snapshot)
}
