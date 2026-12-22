use soroban_sdk::{Address, contractevent};

#[contractevent(topics = ["paid"])]
pub struct Paid {
    pub token: Address,
    pub recipient: Address,
    pub amount: i128,
}

#[contractevent(topics = ["queued"])]
pub struct Queued {
    pub id: u64,
    pub token: Address,
    pub recipient: Address,
    pub remaining: i128,
    pub ready_at: u64,
}

#[contractevent(topics = ["cancelled"])]
pub struct Cancelled {
    pub id: u64,
    pub token: Address,
    pub released: i128,
}

#[contractevent(topics = ["settled"])]
pub struct Settled {
    pub id: u64,
    pub token: Address,
    pub recipient: Address,
    pub paid: i128,
    pub remaining: i128,
}

#[contractevent(topics = ["reclaimed"])]
pub struct Reclaimed {
    pub id: u64,
    pub token: Address,
    pub amount: i128,
}
