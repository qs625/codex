#[derive(Clone, Copy)]
pub enum BudgetLimitSteering {
    Allowed,
    Suppressed,
}

#[derive(Clone, Copy)]
pub enum TerminalMetricEmission {
    Emit,
    Suppress,
}
