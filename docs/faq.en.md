# Frequently asked questions

The Russian version (`docs/faq.md`) is the primary one.

## What is this?

MultiStation (also called DPP in code and docs) is a distributed personal platform. Your computer runs its own node with a web interface in a separate app window. It holds notes, tasks, files, photos, media, messages and communication with relatives. Devices of one family sync with each other directly, without a cloud.

## Is it free?

Yes. The program is free and its source code is open under the GNU GPL version 3 (the `LICENSE` file): modified copies that are passed on must stay open too. The code license does not grant the MultiStation name or the program icon.

## Is it safe? Why does Windows show a SmartScreen window?

SmartScreen warns about programs without a publisher signature it recognises. The project has no paid code-signing certificate, so Windows does not know the publisher. That does not mean the file is malicious, but it does not prove the opposite either: make sure you downloaded the program from the project page or a project mirror.

To run the installer:

1. In the SmartScreen window click "More info".
2. Click "Run anyway".

In-app updates are checked separately: the update manifest is signed with the project key, and the program rejects files that do not match the signed manifest (see `CHANGELOG.md`, version 0.2.7).

## Where is my data stored?

Only on your device. The installer puts the program in `%ProgramFiles%\MultiStation`, and each Windows user’s data lives in `%LOCALAPPDATA%\MultiStation\data`. When run without installing (portable), data is in the `data` folder next to the exe. The database and device key are stored on disk unencrypted and rely on OS protection (backups can be password-protected). Data does not go to third-party servers, except anonymized statistics (see below).

## Do I need administrator rights?

Yes, to install and update: the installer `MultiStation-Setup-<version>.exe` installs the program for all users into `%ProgramFiles%\MultiStation` (Windows shows a UAC prompt). This way ordinary programs cannot change the program folder, and the “My PC” helper with administrator rights becomes available. Updates from the app also go through the signed installer with a UAC prompt. Each user's data is kept in `%LOCALAPPDATA%\MultiStation\data`.

You can also run `dpp-windows-x64.exe` without installing (portable): the program works, its data is kept in the `data` folder next to the exe, but the “My PC” helper with administrator rights is not available (the program calmly tells you so once).

## How do I update and uninstall?

Update: the program checks for updates itself and installs them with your consent (through the signed installer, Windows asks for confirmation); you can also download a new installer and run it over the old version.

Uninstall: “Settings → Apps → MultiStation → Uninstall”. The program closes, shortcuts and program files are removed. Your data (`%LOCALAPPDATA%\MultiStation\data`) is kept by default; the uninstaller asks whether to delete it too (the default button is “No”). Back up anything you want to keep before deleting the data.

If the program was installed the old way (versions 0.2.x, `%LOCALAPPDATA%\MultiStation`), the installer moves it itself: the data stays where it is, the old exe, shortcuts and the Apps entry are removed.

## How is contact with relatives different from messengers?

- Messages and files go directly between family nodes, not through a company server.
- Requests between contact families use end-to-end encryption (X25519 and AES-256-GCM): only the two families can read the request and response bodies.
- If there is no direct route (for example, behind a router), a device of a family member, friend or neighbour can act as an intermediary, only with their consent. These roles are off by default.
- Nothing passes through third-party servers such as cloud messengers.

Caveats. An intermediary technically sees passing requests: the path and size, but not the body contents. Whoever observes the network (an ISP, an intermediary neighbour) may also see the fact and volume of communication. With contacts on older versions, encryption is tried first and then one plain request is made, until the first encrypted exchange happens. Communication will not work if both devices are unreachable from outside and there is no intermediary.

## What about Mac, Linux and iPhone?

Windows 10 and 11 (64-bit) and Android are supported for now. There are no versions for Mac, Linux or iPhone.

## What about Android?

There is an app for Android 8.0 and newer: the `MultiStation-<version>-android.apk` file is on the release page and the download page. It is installed outside an app store: the phone asks you to allow installing from this source.

## What is collected about my usage?

Once a month anonymized statistics are sent: number of devices and members, program version, operating system and an approximate country from the regional settings. Identifiers change every month and the IP address is not stored. Names, messages, files, paths, contacts and device location are not sent. A notice is shown on first launch, and sending can be turned off in settings (the "Anonymized statistics" switch). Details: `docs/privacy-policy.md` (Russian).

## How do I report a bug?

Open an issue in the project repository using the "Bug report" template: it asks for the version (Settings, About), operating system, what you did, what you expected and what happened. Do not paste tokens, contact codes (`dppc2.…`), passwords or personal paths. Report vulnerabilities privately as described in `SECURITY.md`.
