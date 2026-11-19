//! Identifying the caller (session cookie, bearer JWT, API key), the CSRF
//! origin rule, resolving role and permissions, and the precondition verdict
//! "plain enough for native". Together with the precondition logic in
//! `crm-gateway`, this crate is the security boundary of the whole system.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[test]
    fn package_name_is_crm_auth() {
        assert_eq!(env!("CARGO_PKG_NAME"), "crm-auth");
    }
}
