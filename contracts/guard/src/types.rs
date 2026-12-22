use soroban_sdk::{Address, contracterror, contracttype};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetPolicy {
    pub token: Address,
    pub cap: i128,
    pub window_secs: u64,
    pub review_secs: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Withdrawal {
    pub paid: i128,
    pub queued: Option<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pending {
    pub id: u64,
    pub token: Address,
    pub recipient: Address,
    pub remaining: i128,
    pub ready_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Returnable {
    pub token: Address,
    pub amount: i128,
}

#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum GuardError {
    BadConfig = 1,
    BadAmount = 2,
    UnknownToken = 3,
    InsufficientFreeBalance = 4,
    QueueFull = 5,
    QueueNotFound = 6,
    TooEarly = 7,
    NoHeadroom = 8,
    Math = 9,
    Invariant = 10,
    ClockRegressed = 11,
    BadRecipient = 12,
}
