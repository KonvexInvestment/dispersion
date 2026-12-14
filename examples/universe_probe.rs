//! Inspect only the supported TWS market-scanner fields for index membership.
use std::time::Duration;
use tokio::time::timeout;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port = std::env::var("IB_PORT").unwrap_or("7496".into()).parse()?;
    dispersion::ib::check_port(port)?;
    let ib = timeout(
        Duration::from_secs(10),
        ibapi::Client::connect(&format!("127.0.0.1:{port}"), 19618),
    )
    .await??;
    for symbol in ["AAPL", "KO", "BRK B", "BF B"] {
        let c = ibapi::contracts::Contract::stock(symbol).build();
        let d = timeout(Duration::from_secs(12), ib.contract_details(&c).fetch()).await??;
        if d.len() != 1 {
            println!("{symbol} ambiguous");
            continue;
        }
        let detail = &d[0];
        let chains = timeout(
            Duration::from_secs(12),
            ib.option_chain(
                symbol,
                c.security_type.clone().unwrap(),
                detail.contract.contract_id,
            )
            .fetch(),
        )
        .await??;
        let classes = chains
            .iter()
            .map(|chain| &chain.trading_class)
            .collect::<std::collections::BTreeSet<_>>();
        println!(
            "{symbol} · {} · {} · {} · {} · {classes:?}",
            detail.contract.symbol, detail.industry, detail.category, detail.subcategory
        );
    }
    let result = timeout(Duration::from_secs(15), ib.scanner_parameters()).await;
    ib.disconnect().await;
    let xml = result??;
    println!("TWS: {} Bytes", xml.len());
    let keys = [
        "spx",
        "s&amp;p 500",
        "sp500",
        "500 index",
        "constituent",
        "member",
        "sp 500",
        "inindex",
        "indexfilter",
        "indexlist",
        "underlyingindex",
        "indexname",
    ];
    for field in xml.split('<') {
        let search = field.to_ascii_lowercase();
        if field.len() < 160 && keys.iter().any(|k| search.contains(k)) {
            println!("{}", field.trim());
        }
    }
    Ok(())
}
