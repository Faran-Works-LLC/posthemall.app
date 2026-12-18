#!/bin/bash
# Configure the local notarytool profile. Does not upload any installer.
set -euo pipefail
umask 077
profile=post-them-all

echo "Post Them all — Apple notarization setup"
echo "Use the App Store Connect Team Key belonging to your signing team."
echo "Select the original AuthKey_XXXXXXXXXX.p8 file in the file picker."
echo "Apple's notarytool will validate the credentials and save them in Keychain."
echo "This setup does not submit a build."

if ! key_file=$(/usr/bin/osascript -e 'POSIX path of (choose file with prompt "Choose the App Store Connect Team Key (AuthKey_….p8)")'); then
  echo "Setup cancelled."
  exit 1
fi
filename=${key_file##*/}
if [[ ! -r "$key_file" || ! -f "$key_file" || ! "$filename" =~ ^AuthKey_([A-Za-z0-9]+)\.p8$ ]]; then
  echo "Choose a readable Team Key with its original filename, AuthKey_<Key ID>.p8." >&2
  exit 1
fi
key_id=${BASH_REMATCH[1]}
echo "Paste the Issuer ID from Team Keys in App Store Connect and press Return."
IFS= read -r issuer
if [[ ! "$issuer" =~ ^[[:xdigit:]]{8}-[[:xdigit:]]{4}-[[:xdigit:]]{4}-[[:xdigit:]]{4}-[[:xdigit:]]{12}$ ]]; then
  echo "The Issuer ID must be a UUID. Check the Team Keys page." >&2
  exit 1
fi
/usr/bin/xcrun notarytool store-credentials "$profile" --key "$key_file" --key-id "$key_id" --issuer "$issuer" --validate
/usr/bin/xcrun notarytool history --keychain-profile "$profile" --output-format json >/dev/null
echo "Ready. Apple verified the post-them-all profile. You can close this window."
