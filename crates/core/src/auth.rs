//! Signing an account in over MTProto.
//!
//! Telegram asks for a phone number, then a code, then a 2FA password if the
//! account has one. Each answer can be wrong and each can be retyped, so the
//! flow is a small state machine the interface drives one step at a time
//! rather than one long call it cannot interrupt.

use grammers_client::client::{LoginToken, PasswordToken, SignInError};
use grammers_client::sender::RpcError;
use grammers_client::{Client, InvocationError};
use serde::Serialize;
use zeroize::Zeroizing;

use crate::client::Connection;
use crate::session::SessionError;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("that code is not the one telegram sent")]
    InvalidCode,
    #[error("the code has expired, ask for a new one")]
    CodeExpired,
    #[error("that is not the password for this account")]
    InvalidPassword,
    #[error("telegram does not recognise this number")]
    UnknownNumber,
    #[error("this number is banned from telegram")]
    Banned,
    #[error("this number has no account yet, create one in an official client first")]
    NoAccount,
    #[error("too many attempts, wait {0} seconds")]
    FloodWait(u32),
    #[error("this step does not come next")]
    OutOfOrder,
    #[error("telegram said: {0}")]
    Telegram(String),
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// What the interface has to ask for next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    Code,
    /// The account has 2FA on. The hint is whatever the user wrote when they
    /// set the password, and Telegram may not have one.
    Password {
        hint: Option<String>,
    },
    Done,
}

/// One sign in attempt for one account.
pub struct SignIn {
    connection: Connection,
    api_hash: Zeroizing<String>,
    state: State,
}

enum State {
    Fresh,
    AwaitingCode(LoginToken),
    AwaitingPassword(PasswordToken),
    SignedIn,
}

impl SignIn {
    pub fn new(connection: Connection, api_hash: &str) -> Self {
        Self {
            connection,
            api_hash: Zeroizing::new(api_hash.to_owned()),
            state: State::Fresh,
        }
    }

    /// Asks Telegram to send the code. Can be called again to resend it.
    pub async fn request_code(&mut self, phone: &str) -> Result<Step, AuthError> {
        let token = self
            .client()
            .request_login_code(phone, &self.api_hash)
            .await?;
        self.state = State::AwaitingCode(token);
        Ok(Step::Code)
    }

    pub async fn submit_code(&mut self, code: &str) -> Result<Step, AuthError> {
        let State::AwaitingCode(token) = self.take_state() else {
            return Err(AuthError::OutOfOrder);
        };

        match self.client().sign_in(&token, code).await {
            Ok(_) => {
                self.state = State::SignedIn;
                Ok(Step::Done)
            }
            Err(SignInError::PasswordRequired(password)) => {
                let hint = password.hint().map(str::to_owned);
                self.state = State::AwaitingPassword(password);
                Ok(Step::Password { hint })
            }
            Err(error) => {
                // A mistyped code is the common case, so the login token goes
                // back and the next attempt costs nothing extra.
                self.state = State::AwaitingCode(token);
                Err(error.into())
            }
        }
    }

    pub async fn submit_password(&mut self, password: &str) -> Result<Step, AuthError> {
        let State::AwaitingPassword(token) = self.take_state() else {
            return Err(AuthError::OutOfOrder);
        };

        match self.client().check_password(token, password).await {
            Ok(_) => {
                self.state = State::SignedIn;
                Ok(Step::Done)
            }
            Err(SignInError::InvalidPassword(token)) => {
                // Telegram hands the token back precisely so the password can
                // be retyped without starting over.
                self.state = State::AwaitingPassword(token);
                Err(AuthError::InvalidPassword)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Hands back the connection and the session to seal. Only works once the
    /// account is actually signed in.
    pub fn finish(self) -> Result<(Connection, Zeroizing<Vec<u8>>), AuthError> {
        if !matches!(self.state, State::SignedIn) {
            return Err(AuthError::OutOfOrder);
        }
        let snapshot = self.connection.session().snapshot()?;
        Ok((self.connection, snapshot))
    }

    /// Gives up on this attempt and closes the connection behind it. Dropping
    /// a sign in would leave the background task running instead.
    pub async fn cancel(self) {
        self.connection.close().await;
    }

    fn client(&self) -> &Client {
        self.connection.client()
    }

    /// Moves the current state out, so the token inside it can be consumed and
    /// a fresh one put back.
    fn take_state(&mut self) -> State {
        std::mem::replace(&mut self.state, State::Fresh)
    }
}

impl From<InvocationError> for AuthError {
    fn from(error: InvocationError) -> Self {
        match error {
            InvocationError::Rpc(rpc) => rpc.into(),
            other => Self::Telegram(other.to_string()),
        }
    }
}

impl From<RpcError> for AuthError {
    fn from(error: RpcError) -> Self {
        match (error.code, error.name.as_str()) {
            (420, _) => match error.value {
                Some(seconds) => Self::FloodWait(seconds),
                None => Self::FloodWait(0),
            },
            (_, "PHONE_NUMBER_INVALID") => Self::UnknownNumber,
            (_, "PHONE_NUMBER_BANNED") => Self::Banned,
            (_, "PHONE_CODE_EXPIRED") => Self::CodeExpired,
            (_, "PHONE_CODE_INVALID") => Self::InvalidCode,
            _ => Self::Telegram(format!("{} ({})", error.name, error.code)),
        }
    }
}

impl From<SignInError> for AuthError {
    fn from(error: SignInError) -> Self {
        match error {
            SignInError::InvalidCode => Self::InvalidCode,
            SignInError::InvalidPassword(_) => Self::InvalidPassword,
            SignInError::SignUpRequired => Self::NoAccount,
            SignInError::Other(error) => error.into(),
            // Handled where it happens, because it carries the token forward.
            SignInError::PasswordRequired(_) => Self::OutOfOrder,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{ConnectOptions, Connection};
    use crate::session::VaultSession;

    fn sign_in() -> SignIn {
        let connection = Connection::open(ConnectOptions {
            api_id: 1,
            session: VaultSession::new(),
            proxy: None,
        });
        SignIn::new(connection, "0123456789abcdef0123456789abcdef")
    }

    fn rpc(code: i32, name: &str, value: Option<u32>) -> AuthError {
        RpcError {
            code,
            name: name.to_owned(),
            value,
            caused_by: None,
        }
        .into()
    }

    #[tokio::test]
    async fn a_code_cannot_be_submitted_before_one_is_asked_for() {
        let mut sign_in = sign_in();
        assert!(matches!(
            sign_in.submit_code("12345").await,
            Err(AuthError::OutOfOrder)
        ));
    }

    #[tokio::test]
    async fn a_password_cannot_be_submitted_before_the_code() {
        let mut sign_in = sign_in();
        assert!(matches!(
            sign_in.submit_password("hunter2").await,
            Err(AuthError::OutOfOrder)
        ));
    }

    #[tokio::test]
    async fn there_is_no_session_to_store_until_the_account_is_in() {
        assert!(matches!(sign_in().finish(), Err(AuthError::OutOfOrder)));
    }

    #[test]
    fn a_flood_wait_keeps_its_duration() {
        assert!(matches!(
            rpc(420, "FLOOD_WAIT", Some(31)),
            AuthError::FloodWait(31)
        ));
    }

    #[test]
    fn the_errors_worth_acting_on_get_their_own_variant() {
        assert!(matches!(
            rpc(400, "PHONE_NUMBER_INVALID", None),
            AuthError::UnknownNumber
        ));
        assert!(matches!(
            rpc(400, "PHONE_CODE_EXPIRED", None),
            AuthError::CodeExpired
        ));
        assert!(matches!(
            rpc(401, "PHONE_NUMBER_BANNED", None),
            AuthError::Banned
        ));
    }

    #[test]
    fn anything_else_is_passed_through_with_its_name() {
        let AuthError::Telegram(message) = rpc(500, "INTERDC_CALL_ERROR", None) else {
            panic!("expected a passthrough");
        };
        assert!(message.contains("INTERDC_CALL_ERROR"));
        assert!(message.contains("500"));
    }

    #[test]
    fn a_missing_account_is_not_reported_as_a_wrong_code() {
        assert!(matches!(
            AuthError::from(SignInError::SignUpRequired),
            AuthError::NoAccount
        ));
        assert!(matches!(
            AuthError::from(SignInError::InvalidCode),
            AuthError::InvalidCode
        ));
    }
}
