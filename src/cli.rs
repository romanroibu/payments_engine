use anyhow::Context;
use clap::Parser;
use rust_decimal::prelude::*;

use super::account::{AccountSnapshot, AccountUpdate, ClientId, TransactionId};
use super::engine::PaymentEngine;

/// Process payments from a CSV file and output account balances.
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// The path to the input CSV file to read
    csv_path: std::path::PathBuf,
}

pub fn run() -> anyhow::Result<()> {
    let Args { csv_path } = Args::parse();

    let csv_reader = CsvTransactionReader::from_path(csv_path)?;
    let mut csv_writer = CsvAccountWriter::from_stdout();

    pipeline(csv_reader, &mut csv_writer);
    Ok(())
}

fn pipeline<R: std::io::Read, W: std::io::Write>(
    csv_reader: CsvTransactionReader<R>,
    csv_writer: &mut CsvAccountWriter<W>,
) {
    let engine = engine_with_reader(csv_reader);

    for snapshot in get_snapshots(&engine, false) {
        csv_writer.write(&snapshot);
    }
}

fn engine_with_reader<R: std::io::Read>(reader: CsvTransactionReader<R>) -> PaymentEngine {
    let mut engine = PaymentEngine::new();

    for (client_id, update) in reader {
        engine.process(client_id, update);
    }

    engine
}

fn get_snapshots<'a>(
    engine: &'a PaymentEngine,
    sorted: bool,
) -> impl Iterator<Item = AccountSnapshot> + 'a {
    get_client_ids(engine, sorted).filter_map(|id| engine.account_snapshot(id))
}

fn get_client_ids<'a>(
    engine: &'a PaymentEngine,
    sorted: bool,
) -> Box<dyn Iterator<Item = &'a ClientId> + 'a> {
    let iter = engine.client_ids();

    if sorted {
        let mut ids = iter.collect::<Vec<_>>();
        ids.sort();
        let iter = ids.into_iter();
        Box::new(iter)
    } else {
        Box::new(iter)
    }
}

#[derive(Debug, serde::Deserialize)]
struct CsvTransaction {
    r#type: String,
    client: ClientId,
    tx: TransactionId,
    amount: Option<Decimal>,
}

impl CsvTransaction {
    fn amount(&self) -> anyhow::Result<Decimal> {
        self.amount.context("missing required amount")
    }
}

impl TryInto<(ClientId, AccountUpdate)> for CsvTransaction {
    type Error = anyhow::Error;
    fn try_into(self) -> Result<(ClientId, AccountUpdate), Self::Error> {
        use AccountUpdate::*;
        let tx_type = self.r#type.trim().to_lowercase();
        let tx_id = self.tx;
        let client_id = self.client;

        let update = match tx_type.as_str() {
            "deposit" => Deposit {
                tx_id,
                amount: self.amount()?,
            },
            "withdrawal" => Withdrawal {
                tx_id,
                amount: self.amount()?,
            },
            "dispute" => Dispute { tx_id },
            "resolve" => Resolve { tx_id },
            "chargeback" => Chargeback { tx_id },
            value => anyhow::bail!("Unknown transaction type: {value}"),
        };
        Ok((client_id, update))
    }
}

#[derive(serde::Serialize)]
pub struct CsvAccount {
    client: ClientId,
    available: Decimal,
    held: Decimal,
    total: Decimal,
    locked: bool,
}

impl From<&AccountSnapshot> for CsvAccount {
    fn from(account: &AccountSnapshot) -> Self {
        CsvAccount {
            client: account.client_id,
            available: account.balance_available,
            held: account.balance_disputed,
            total: account.balance_total,
            locked: account.is_frozen,
        }
    }
}

pub struct CsvTransactionReader<R: std::io::Read> {
    reader: csv::Reader<R>,
}

impl CsvTransactionReader<std::fs::File> {
    pub fn from_path(path: std::path::PathBuf) -> anyhow::Result<Self> {
        let file = std::fs::File::open(&path).context("failed to open csv file")?;
        Ok(Self::from_reader(file))
    }
}

impl<R: std::io::Read> CsvTransactionReader<R> {
    pub fn from_reader(reader: R) -> Self {
        let reader = Self::builder().from_reader(reader);
        CsvTransactionReader { reader }
    }

    fn builder() -> csv::ReaderBuilder {
        let mut builder = csv::ReaderBuilder::new();
        builder.trim(csv::Trim::All);
        builder.flexible(true);
        builder
    }

    fn read(&mut self) -> Option<(ClientId, AccountUpdate)> {
        while let Some(row) = self.reader.deserialize::<CsvTransaction>().next() {
            let row = match row {
                Ok(value) => value,
                Err(err) => {
                    eprintln!("failed to deserialize csv row: {:?}", err);
                    continue; // Skip malformed rows
                }
            };
            let row = match row.try_into() {
                Ok(value) => value,
                Err(err) => {
                    eprintln!("failed to transform csv row: {:?}", err);
                    continue; // Skip malformed rows
                }
            };
            return Some(row);
        }
        None
    }
}

impl<R: std::io::Read> Iterator for CsvTransactionReader<R> {
    type Item = (ClientId, AccountUpdate);
    fn next(&mut self) -> Option<Self::Item> {
        self.read()
    }
}

pub struct CsvAccountWriter<W: std::io::Write> {
    writer: csv::Writer<W>,
}

impl CsvAccountWriter<std::io::Stdout> {
    pub fn from_stdout() -> Self {
        let writer = Self::builder().from_writer(std::io::stdout());
        CsvAccountWriter { writer }
    }
}

impl CsvAccountWriter<std::fs::File> {
    #[allow(unused)]
    pub fn from_path(path: std::path::PathBuf) -> anyhow::Result<Self> {
        let file = std::fs::File::create(&path).context("failed to create output csv file")?;
        Ok(Self::from_writer(file))
    }
}

impl<W: std::io::Write> CsvAccountWriter<W> {
    pub fn from_writer(writer: W) -> Self {
        let writer = Self::builder().from_writer(writer);
        CsvAccountWriter { writer }
    }

    fn builder() -> csv::WriterBuilder {
        let mut builder = csv::WriterBuilder::new();
        builder.has_headers(true);
        builder
    }

    pub fn write(&mut self, row: &AccountSnapshot) {
        let row = CsvAccount::from(row);
        match self.writer.serialize(&row) {
            Ok(()) => (),
            Err(err) => eprintln!("failed to serialize csv row: {:?}", err),
        };
    }

    pub fn flush(&mut self) {
        if let Err(err) = self.writer.flush() {
            eprintln!("failed to flush csv writer: {:?}", err);
        }
    }
}

impl<W: std::io::Write> Drop for CsvAccountWriter<W> {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::*;

    #[test]
    fn test_basic_deposits_and_withdrawals() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 1.0
            deposit, 2, 2, 2.0
            deposit, 1, 3, 2.0
            withdrawal, 1, 4, 1.5
            withdrawal, 2, 5, 3.0
        ",
            &[
                snapshot(1, dec!(1.5), dec!(0.0), dec!(1.5), false),
                snapshot(2, dec!(2.0), dec!(0.0), dec!(2.0), false),
            ],
        );
    }

    #[test]
    fn test_dispute_and_resolve() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            dispute, 1, 1,
            resolve, 1, 1,
        ",
            &[snapshot(1, dec!(5.0), dec!(0.0), dec!(5.0), false)],
        );
    }

    #[test]
    fn test_dispute_and_chargeback() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            deposit, 1, 2, 3.0
            dispute, 1, 1,
            chargeback, 1, 1,
        ",
            &[snapshot(1, dec!(3.0), dec!(0.0), dec!(3.0), true)],
        );
    }

    #[test]
    fn test_locked_account_ignores_further_transactions() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            dispute, 1, 1,
            chargeback, 1, 1,
            deposit, 1, 2, 10.0
        ",
            &[snapshot(1, dec!(0.0), dec!(0.0), dec!(0.0), true)],
        );
    }

    #[test]
    fn test_withdrawal_insufficient_funds() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 1.0
            withdrawal, 1, 2, 2.0
        ",
            &[snapshot(1, dec!(1.0), dec!(0.0), dec!(1.0), false)],
        );
    }

    #[test]
    fn test_dispute_nonexistent_tx() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 1.0
            dispute, 1, 99,
        ",
            &[snapshot(1, dec!(1.0), dec!(0.0), dec!(1.0), false)],
        );
    }

    #[test]
    fn test_cross_client_dispute_ignored() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            deposit, 2, 2, 3.0
            dispute, 2, 1,
        ",
            &[
                snapshot(1, dec!(5.0), dec!(0.0), dec!(5.0), false),
                snapshot(2, dec!(3.0), dec!(0.0), dec!(3.0), false),
            ],
        );
    }

    #[test]
    fn test_duplicate_deposit_ignored() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            deposit, 1, 1, 5.0
        ",
            &[snapshot(1, dec!(5.0), dec!(0.0), dec!(5.0), false)],
        );
    }

    #[test]
    fn test_dispute_held_then_resolve() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 10.0
            dispute, 1, 1,
        ",
            &[snapshot(1, dec!(0.0), dec!(10.0), dec!(10.0), false)],
        );
    }

    #[test]
    fn test_precision_four_decimal_places() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 1.1234
            withdrawal, 1, 2, 0.1234
        ",
            &[snapshot(1, dec!(1.0), dec!(0.0), dec!(1.0), false)],
        );
    }

    #[test]
    fn test_resolve_without_dispute_ignored() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            resolve, 1, 1,
        ",
            &[snapshot(1, dec!(5.0), dec!(0.0), dec!(5.0), false)],
        );
    }

    #[test]
    fn test_chargeback_without_dispute_ignored() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            chargeback, 1, 1,
        ",
            &[snapshot(1, dec!(5.0), dec!(0.0), dec!(5.0), false)],
        );
    }

    #[test]
    fn test_multiple_disputes_on_same_tx() {
        assert_pipeline(
            "\
            type, client, tx, amount
            deposit, 1, 1, 5.0
            dispute, 1, 1,
            dispute, 1, 1,
        ",
            // Second dispute should be ignored – held should be 5, not 10
            &[snapshot(1, dec!(0.0), dec!(5.0), dec!(5.0), false)],
        );
    }

    fn assert_pipeline(input: &str, expected_output: &[AccountSnapshot]) {
        let input = input
            .trim()
            .lines()
            .map(|line| format!("{}\n", line.trim()))
            .collect::<String>();

        let reader = CsvTransactionReader::from_reader(input.as_bytes());
        let engine = engine_with_reader(reader);

        let mut snapshots = get_snapshots(&engine, true);
        for expected in expected_output {
            assert_account_some(snapshots.next(), expected);
        }
        assert_account_none(snapshots.next());
    }

    fn assert_account_some(actual: Option<AccountSnapshot>, expected: &AccountSnapshot) {
        let id = expected.client_id.0;
        assert_eq!(
            actual.is_some(),
            true,
            "expected account snapshot for client {}, but got None",
            id
        );
        let actual = actual.unwrap();
        assert_eq!(
            actual.client_id.0, expected.client_id.0,
            "expected client_id {} but got {}",
            id, actual.client_id.0
        );
        assert_eq!(
            actual.balance_available, expected.balance_available,
            "unexpected available balance for client {}",
            id
        );
        assert_eq!(
            actual.balance_disputed, expected.balance_disputed,
            "unexpected disputed balance for client {}",
            id
        );
        assert_eq!(
            actual.balance_total, expected.balance_total,
            "unexpected total balance for client {}",
            id
        );
        assert_eq!(
            actual.is_frozen, expected.is_frozen,
            "unexpected frozen status for client {}",
            id
        );
    }

    fn assert_account_none(actual: Option<AccountSnapshot>) {
        assert_eq!(
            actual.is_none(),
            true,
            "expected no account snapshot, but got {:?}",
            actual.unwrap()
        );
    }

    fn snapshot(
        client_id: u16,
        available: Decimal,
        disputed: Decimal,
        total: Decimal,
        frozen: bool,
    ) -> AccountSnapshot {
        AccountSnapshot {
            client_id: ClientId(client_id),
            balance_available: available,
            balance_disputed: disputed,
            balance_total: total,
            is_frozen: frozen,
        }
    }
}
