use std::collections::{HashMap, HashSet};

use rust_decimal::prelude::*;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct ClientId(pub u16);

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct TransactionId(pub u32);

#[derive(Debug)]
pub enum AccountUpdate {
    Deposit {
        tx_id: TransactionId,
        amount: Decimal,
    },
    Withdrawal {
        tx_id: TransactionId,
        amount: Decimal,
    },

    Dispute {
        tx_id: TransactionId,
    },
    Resolve {
        tx_id: TransactionId,
    },
    Chargeback {
        tx_id: TransactionId,
    },
}

#[allow(unused)]
#[derive(Debug)]
enum Transaction {
    Deposit {
        tx_id: TransactionId,
        amount: Decimal,
    },
    Withdrawal {
        tx_id: TransactionId,
        amount: Decimal,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct AccountSnapshot {
    pub client_id: ClientId,
    pub balance_available: Decimal,
    pub balance_disputed: Decimal,
    pub balance_total: Decimal,
    pub is_frozen: bool,
}

#[derive(Debug)]
pub struct AccountState {
    id: ClientId,
    balance_available: Decimal,
    balance_disputed: Decimal,
    is_frozen: bool,

    txs: HashMap<TransactionId, Transaction>,
    deposit_ids_disputed: HashSet<TransactionId>,
}

impl AccountState {
    pub fn new(id: ClientId) -> Self {
        AccountState {
            id,
            balance_available: Default::default(),
            balance_disputed: Default::default(),
            is_frozen: Default::default(),
            txs: Default::default(),
            deposit_ids_disputed: Default::default(),
        }
    }

    pub fn snapshot(&self) -> AccountSnapshot {
        AccountSnapshot {
            client_id: self.id,
            balance_available: self.balance_available,
            balance_disputed: self.balance_disputed,
            balance_total: self.balance_total(),
            is_frozen: self.is_frozen,
        }
    }

    fn balance_total(&self) -> Decimal {
        self.balance_available + self.balance_disputed
    }

    pub fn update(&mut self, tx: AccountUpdate) {
        match tx {
            AccountUpdate::Deposit { tx_id, amount } => self.deposit(tx_id, amount),
            AccountUpdate::Withdrawal { tx_id, amount } => self.withdrawal(tx_id, amount),
            AccountUpdate::Dispute { tx_id } => self.dispute(tx_id),
            AccountUpdate::Resolve { tx_id } => self.resolve(tx_id),
            AccountUpdate::Chargeback { tx_id } => self.chargeback(tx_id),
        }
    }

    fn deposit(&mut self, tx_id: TransactionId, amount: Decimal) {
        if self.is_frozen {
            // deposits on frozen accounts are ignored
            return;
        }

        if self.txs.contains_key(&tx_id) {
            // transactions with duplicate ids are ignored
            return;
        }

        if amount <= Decimal::ZERO {
            // invalid negative or zero amounts are ignored
            return;
        }

        self.balance_available += amount;
        self.txs
            .insert(tx_id, Transaction::Deposit { tx_id, amount });
    }

    fn withdrawal(&mut self, tx_id: TransactionId, amount: Decimal) {
        if self.is_frozen {
            // withdrawals on frozen accounts are ignored
            return;
        }

        if self.txs.contains_key(&tx_id) {
            // transactions with duplicate ids are ignored
            return;
        }

        if amount <= Decimal::ZERO {
            // invalid negative or zero amounts are ignored
            return;
        }

        if self.balance_available < amount {
            // withdrawals with inssuficent funds are ignored
            return;
        }

        self.balance_available -= amount;
        self.txs
            .insert(tx_id, Transaction::Withdrawal { tx_id, amount });
    }

    fn dispute(&mut self, tx_id: TransactionId) {
        if self.is_frozen {
            // disputes on frozen accounts are ignored
            return;
        }

        if self.deposit_ids_disputed.contains(&tx_id) {
            // disputes for already disputed transactions are ignored
            return;
        }

        let amount = match self.txs.get(&tx_id) {
            Some(Transaction::Deposit { amount, .. }) => *amount,
            Some(Transaction::Withdrawal { .. }) => return, // only deposits can be disputed
            None => return, // disputes for non-existent transactions are ignored
        };

        self.balance_disputed += amount;
        self.balance_available -= amount;
        self.deposit_ids_disputed.insert(tx_id);
    }

    fn resolve(&mut self, tx_id: TransactionId) {
        if self.is_frozen {
            // withdrawals on frozen accounts are ignored
            return;
        }

        if !self.deposit_ids_disputed.contains(&tx_id) {
            // resolves for non-disputed transactions are ignored
            return;
        }

        let amount = match self.txs.get(&tx_id) {
            Some(Transaction::Deposit { amount, .. }) => *amount,
            Some(Transaction::Withdrawal { .. }) => return, // only deposits can be resolved
            None => return, // resolves for non-existent transactions are ignored
        };

        self.balance_disputed -= amount;
        self.balance_available += amount;
        self.deposit_ids_disputed.remove(&tx_id);
    }

    fn chargeback(&mut self, tx_id: TransactionId) {
        if self.is_frozen {
            // withdrawals on frozen accounts are ignored
            return;
        }

        if !self.deposit_ids_disputed.contains(&tx_id) {
            // chargebacks for non-disputed transactions are ignored
            return;
        }

        let amount = match self.txs.get(&tx_id) {
            Some(Transaction::Deposit { amount, .. }) => *amount,
            Some(Transaction::Withdrawal { .. }) => return, // only deposits can be chargeedback
            None => return, // chargebacks for non-existent transactions are ignored
        };

        self.balance_disputed -= amount;
        self.is_frozen = true;
        self.deposit_ids_disputed.remove(&tx_id);
    }
}
