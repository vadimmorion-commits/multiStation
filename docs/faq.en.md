# Frequently asked questions

The Russian version (`docs/faq.md`) is the primary one.

## What is this?

MultiStation (also called DPP in code and docs) is a distributed personal platform. Your computer runs its own node with a web interface in a separate app window. It holds notes, tasks, files, photos, media, messages and communication with relatives. Devices of one family sync with each other directly, without a cloud.

## Is it free?

The terms and license will be given in the `LICENSE` file. Until that file is added, the repository has no definitive answer.

## Is it safe? Why does Windows show a SmartScreen window?

SmartScreen warns about programs without a publisher signature it recognises. The project has no paid code-signing certificate, so Windows does not know the publisher. That does not mean the file is malicious, but it does not prove the opposite either: make sure you downloaded the program from the project page or a project mirror.

To run the installer:

1. In the SmartScreen window click "More info".
2. Click "Run anyway".

In-app updates are checked separately: the update manifest is signed with the project key, and the program rejects files that do not match the signed manifest (see `CHANGELOG.md`, version 0.2.7).

## Where is my data stored?

Only on your device. The installer puts the program in `%LOCALAPPDATA%\MultiStation`; user data lives in the `data` subfolder next to it. The database and device key are stored on disk unencrypted and rely on OS protection (backups can be password-protected). Data does not go to third-party servers, except anonymized statistics (see below).

## Do I need administrator rights?

The installer installs to the current user's folder (`%LOCALAPPDATA%`), so administrator rights should not be needed to install. Some features may need them, for example allowing inbound traffic in the firewall for communication between devices on a local network.

## How do I update and uninstall?

Update: the program checks for updates itself and installs them with your consent; you can also download a new installer and run it over the old version.

Uninstall: run `uninstall.cmd` from `%LOCALAPPDATA%\MultiStation`. It closes the program and removes shortcuts and program files. Your data (`%LOCALAPPDATA%\MultiStation\data`) is kept: delete it manually if you no longer need it, after backing up anything you want to keep.

## How is contact with relatives different from messengers?

- Messages and files go directly between family nodes, not through a company server.
- Requests between contact families use end-to-end encryption (X25519 and AES-256-GCM): only the two families can read the request and response bodies.
- If there is no direct route (for example, behind a router), a device of a family member, friend or neighbour can act as an intermediary, only with their consent. These roles are off by default.
- Nothing passes through third-party servers such as cloud messengers.

Caveats. An intermediary technically sees passing requests: the path and size, but not the body contents. Whoever observes the network (an ISP, an intermediary neighbour) may also see the fact and volume of communication. With contacts on older versions, encryption is tried first and then one plain request is made, until the first encrypted exchange happens. Communication will not work if both devices are unreachable from outside and there is no intermediary.

## What about Mac, Linux and iPhone?

Only Windows is supported for now. There are no versions for Mac, Linux or iPhone.

## What about Android?

The Android app is in development. There is no ready APK to download yet.

## What is collected about my usage?

Once a month anonymized statistics are sent: number of devices and members, program version, operating system and an approximate country from the regional settings. Identifiers change every month and the IP address is not stored. Names, messages, files, paths, contacts and device location are not sent. A notice is shown on first launch, and sending can be turned off in settings (the "Anonymized statistics" switch). Details: `docs/privacy-policy.md` (Russian).

## How do I report a bug?

Open an issue in the project repository using the "Bug report" template: it asks for the version (Settings, About), operating system, what you did, what you expected and what happened. Do not paste tokens, contact codes (`dppc2.…`), passwords or personal paths. Report vulnerabilities privately as described in `SECURITY.md`.
