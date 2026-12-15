use super::{GoalError, Instant, Run};
use crate::check_store::process;

impl Run<'_> {
    pub(super) fn refused(&mut self, args: Vec<String>, reason: &str) -> Result<(), GoalError> {
        self.refused_code(args, reason, 1)
    }

    pub(super) fn refused_usage(
        &mut self,
        args: Vec<String>,
        reason: &str,
    ) -> Result<(), GoalError> {
        self.refused_code(args, reason, 2)
    }

    fn refused_code(
        &mut self,
        args: Vec<String>,
        reason: &str,
        code: i32,
    ) -> Result<(), GoalError> {
        let timeout = self.timeout()?;
        let start = Instant::now();
        let result = process::run(self.binary, &args, timeout, code);
        self.session
            .meter
            .record(start.elapsed().as_millis() as u64);
        let raw = result?;
        if !raw.stdout.is_empty() || !raw.stderr.contains(reason) {
            return Err(GoalError::Invalid(
                "wrong reason or data exposed on refusal".into(),
            ));
        }
        Ok(())
    }
}
