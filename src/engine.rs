use std::collections::HashMap;

use crate::account::AccountSnapshot;

use super::account::{AccountState, AccountUpdate, ClientId};

pub struct PaymentEngine {
    accounts: HashMap<ClientId, AccountState>,
}

impl PaymentEngine {
    pub fn new() -> Self {
        PaymentEngine {
            accounts: HashMap::new(),
        }
    }

    pub fn client_ids(&self) -> impl Iterator<Item = &ClientId> {
        self.accounts.keys()
    }

    pub fn account_snapshot(&self, client_id: &ClientId) -> Option<AccountSnapshot> {
        self.accounts
            .get(client_id)
            .map(|account| account.snapshot())
    }

    pub fn process(&mut self, client_id: ClientId, update: AccountUpdate) {
        let account = self
            .accounts
            .entry(client_id)
            .or_insert_with(|| AccountState::new(client_id));

        account.update(update);
    }
}
