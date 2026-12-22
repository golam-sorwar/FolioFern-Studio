# Signing the installers

Without a signature, macOS says *Apple could not verify…* and Windows says *Windows protected your PC*. Nothing in the application can switch these messages off. Only a certificate can, and only the owner of the project can get one. The system stops the application before any of its own code runs, so it can't show a question of its own first. Until then, `packaging/install-mac.sh` installs it on a Mac without the message.

## macOS

Apple charges a yearly fee for the [Apple Developer Program](https://developer.apple.com/programs/). A free Apple account can't do this.

1. Join the Apple Developer Program.
2. In *Certificates, Identifiers & Profiles*, create a **Developer ID Application** certificate and open it on a Mac.
3. In *Keychain Access*, export it with its private key as a `.p12` file with a password.
4. At [account.apple.com](https://account.apple.com), create an app-specific password.
5. On GitHub, open **Settings → Secrets and variables → Actions** and add:

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | The result of `base64 -i certificate.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | The password of the `.p12` file |
| `APPLE_ID` | The e-mail address of the Apple account |
| `APPLE_PASSWORD` | The app-specific password, not the normal one |
| `APPLE_TEAM_ID` | The Team ID under *Membership details* |

The next version is then signed, sent to Apple for checking, and tested with the same check a Mac makes before opening a download. Nothing else has to change. If a secret is missing, the build stops and says so.

## Windows

| Way | Cost | Note |
| --- | --- | --- |
| [SignPath Foundation](https://signpath.org/) | Free for open-source projects it accepts | Windows shows *SignPath Foundation* as the publisher. The owner applies, uses two-step sign-in and approves each version |
| [Azure or a certificate seller](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) | Paid | Windows shows the owner's name |

The build is not connected to either yet. That is done once one is chosen. A new signature can still show the warning until enough people have used it.

## Rules

- Never put a certificate, key or password in the repository, an issue or a chat. GitHub's secrets are the only place for them.
- Keep a copy of the `.p12` file somewhere safe. Revoke the certificate at Apple if it is ever lost.
