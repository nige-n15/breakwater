use laravel::model::{BelongsTo, model};

/// The single row that says whether pots may buy.
#[model]
pub struct Control {
    pub id: i64,
    pub buying: bool,
    /// The fund hit its floor. Only `fund:restart` clears this.
    pub stopped: bool,
    /// What the floor is measured from.
    pub fund_start: i64,
    pub ticked_at: i64,
}

#[model]
pub struct Pot {
    pub id: i64,
    /// Percent of the pot put into Bitcoin at each buy.
    pub size: i64,
    /// Percent below its peak at which the pot stops buying.
    pub max_drop: i64,
    pub capital: i64,
    pub cash: i64,
    pub units: i64,
    pub fees: i64,
    pub peak: i64,
    pub value: i64,
    pub locked: bool,
    pub decided_day: Option<i64>,
    pub started_at: i64,
    pub marked_at: i64,
}

#[model]
pub struct Trade {
    pub id: i64,
    pub pot_id: i64,
    pub time: i64,
    pub side: String,
    pub price: i64,
    pub quantity: i64,
    pub fee: i64,
    pub cash: i64,
    pub units: i64,
    #[belongs_to]
    pub pot: BelongsTo<Pot>,
}

#[model]
pub struct Mark {
    pub id: i64,
    pub pot_id: i64,
    pub hour: i64,
    pub value: i64,
}
