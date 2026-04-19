# Payments Engine

A simple payments processing engine that reads a CSV of transactions, updates client accounts, and outputs final balances.

## Build & Run

```bash
cargo build --release
cargo run -- transactions.csv > accounts.csv
```

## Testing

```bash
cargo test
```

## Assumptions

- **Transaction IDs are per-account unique**: Duplicate transaction IDs within the same account are rejected.
- **Only deposits are disputable**: Withdrawals cannot be disputed; disputes on withdrawals are ignored.
- **Negative/zero amounts rejected**: Deposits and withdrawals with non-positive amounts are ignored.
- **Malformed rows skipped**: CSV parse errors are logged to stderr and the row is skipped.
- **Decimal precision**: All amounts use `rust_decimal::Decimal` for exact arithmetic.
- **Locked accounts immutable**: Once charged back, an account rejects all further transactions.

## Implementation

- **CLI**: Streaming CSV reader/writer using the `csv` crate with whitespace trimming and flexible column parsing.
- **Engine**: In-memory HashMap of client accounts, one per unique client ID.
- **Account**: Per-client state machine tracking balance, held funds, and dispute status.

## Use of AI Tools

- **GitHub Copilot** was used for:
  - Test case generation and edge-case discovery
  - README document generation
  - Code quality review feedback
