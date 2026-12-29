//! The items of one service in one keychain file.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, Limit, Reference, SearchResult};
use security_framework::os::macos::keychain::{KeychainUserInteractionLock, SecKeychain};
use security_framework::os::macos::keychain_item::SecKeychainItem;
use security_framework::os::macos::passwords::SecKeychainItemPassword;
use yw_secret::ports::VaultError;

/// The keychain is locked, or does not let this program read the item. It is one code for both.
const AUTHENTICATION_FAILED: i32 = -25293;
/// The person would have to be asked.
const INTERACTION_NOT_ALLOWED: i32 = -25308;
/// An item of this service and account is there.
const DUPLICATE: i32 = -25299;
/// There is no such item.
const NOT_FOUND: i32 = -25300;

/// Kept for as long as the process runs: dropping it would let the keychain ask the person again.
static SILENCE: Mutex<Option<KeychainUserInteractionLock>> = Mutex::new(None);

/// Makes the keychain answer at once where it would ask the person, in the whole process and for good.
pub(super) fn silence_keychain() -> Result<(), VaultError> {
    let mut silence = SILENCE.lock().unwrap_or_else(PoisonError::into_inner);
    if silence.is_none() {
        *silence = Some(SecKeychain::disable_user_interaction().map_err(unavailable)?);
    }
    Ok(())
}

pub(super) struct Items<'a> {
    keychain: SecKeychain,
    service: &'a str,
}

impl<'a> Items<'a> {
    pub(super) fn open(keychain: &Path, service: &'a str) -> Result<Self, VaultError> {
        Ok(Self {
            keychain: SecKeychain::open(keychain).map_err(unavailable)?,
            service,
        })
    }

    /// The accounts of all items, none for an item whose account is empty. This asks for no access to
    /// them, so it tells of items of other programs too, and of a locked keychain's.
    pub(super) fn accounts(&self) -> Result<Vec<Option<String>>, VaultError> {
        let found = self.find(self.search().load_attributes(true))?;
        Ok(found
            .iter()
            .map(|item| item.simplify_dict()?.remove("acct"))
            // Asked for an empty account, the system reads whichever item comes first.
            .map(|account| account.filter(|account| !account.is_empty()))
            .collect())
    }

    /// The content of the item `account`, which is there.
    pub(super) fn read(&self, account: &str) -> Result<SecKeychainItemPassword, VaultError> {
        match self.keychain.find_generic_password(self.service, account) {
            Ok((content, _)) => Ok(content),
            Err(error) if is_shut(error) => Err(self.why_shut(account)),
            Err(error) => Err(unavailable(error)),
        }
    }

    /// Makes a new item, which this program alone can read. One of this account that is there already
    /// is an error, and stays as it is.
    pub(super) fn add(&self, account: &str, content: &[u8]) -> Result<(), VaultError> {
        self.keychain
            .add_generic_password(self.service, account, content)
            .map_err(|error| {
                if is_shut(error) {
                    VaultError::Locked
                } else {
                    unavailable(error)
                }
            })
    }

    /// Deletes the item `account`, whoever made it. The system does not say whether it did: look at
    /// [`accounts`](Self::accounts) afterwards.
    pub(super) fn delete(&self, account: &str) -> Result<(), VaultError> {
        for item in self.references(self.search().account(account))? {
            item.delete();
        }
        Ok(())
    }

    /// Deletes every item but `account`, whoever made them, and none where that one cannot be told from
    /// the others. Whether they are gone is seen as after [`delete`](Self::delete).
    ///
    /// The items are told apart themselves, not by their accounts: another program can make one
    /// without any.
    pub(super) fn delete_others(&self, account: &str) -> Result<(), VaultError> {
        let kept = self.references(self.search().account(account))?;
        let (same, others): (Vec<_>, Vec<_>) = self
            .references(&mut self.search())?
            .into_iter()
            .partition(|item| kept.contains(item));
        if same.len() == 1 {
            for item in others {
                item.delete();
            }
        }
        Ok(())
    }

    /// Why the item `account` could not be read. An item of the same account is refused as a duplicate
    /// where the keychain is open, and nothing can be added where it is locked.
    fn why_shut(&self, account: &str) -> VaultError {
        match self
            .keychain
            .add_generic_password(self.service, account, b"")
        {
            Err(error) if error.code() == DUPLICATE => VaultError::Refused,
            Err(error) if is_shut(error) => VaultError::Locked,
            Err(error) => unavailable(error),
            // Another program deleted the item meanwhile, so this made an empty one.
            Ok(()) => self.delete(account).err().unwrap_or(VaultError::Refused),
        }
    }

    fn search(&self) -> ItemSearchOptions {
        let mut search = ItemSearchOptions::new();
        search
            .keychains(std::slice::from_ref(&self.keychain))
            .class(ItemClass::generic_password())
            .service(self.service)
            .limit(Limit::All);
        search
    }

    fn references(
        &self,
        search: &mut ItemSearchOptions,
    ) -> Result<Vec<SecKeychainItem>, VaultError> {
        let found = self.find(search.load_refs(true))?;
        Ok(found
            .into_iter()
            .filter_map(|item| {
                let SearchResult::Ref(Reference::KeychainItem(item)) = item else {
                    return None;
                };
                Some(item)
            })
            .collect())
    }

    fn find(&self, search: &ItemSearchOptions) -> Result<Vec<SearchResult>, VaultError> {
        match search.search() {
            Err(error) if error.code() == NOT_FOUND => Ok(Vec::new()),
            found => found.map_err(unavailable),
        }
    }
}

fn is_shut(error: Error) -> bool {
    matches!(
        error.code(),
        AUTHENTICATION_FAILED | INTERACTION_NOT_ALLOWED
    )
}

fn unavailable(error: Error) -> VaultError {
    VaultError::Unavailable(Box::new(error))
}
