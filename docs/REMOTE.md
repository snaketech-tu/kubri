# Remote access

Use the Kubri on your computer from your phone, a tablet or another device of yours. The device reaches your clusters through the Kubri desktop app, with the credentials on your computer. It needs no kubeconfig of its own, and nothing of your clusters is stored on it.

Remote access is a preview. It works through [Tailscale](https://tailscale.com), which gives your computer an HTTPS address that only your devices can reach.

## What you need

- The Kubri desktop app on the computer with your clusters. kubri-server in the browser does not offer remote access.
- Tailscale on that computer, signed in with your own account. A tagged computer does not work, because Kubri could then not tell your devices from others.
- HTTPS certificates turned on in your tailnet. If they are off, Kubri shows a button that opens the page in Tailscale where you turn them on. Certificate logs are public, so the names of your computer and your tailnet show up there.
- On Linux, Tailscale has to let your user publish a port. Kubri shows the command to run once: `sudo tailscale set --operator=$USER`.
- On the phone, a browser that can use passkeys, such as Safari, Chrome or Firefox, and Face ID, a fingerprint or a PIN.

## Turning it on

Open **Remote access…** with `:remote`, or in **Settings → Remote access**. Kubri checks that Tailscale is ready and says what is missing if it is not. Then choose how the phone reaches Kubri:

- **Only my devices** (recommended). The phone needs the Tailscale app, signed in with your account. Kubri can then be reached only inside your tailnet, and only from your own account.
- **Without an app on the phone** (experimental). This choice shows only after you turn on **Remote access over the internet** in **Settings → Remote access**. Kubri goes on the internet through Tailscale Funnel, and the phone only opens the address. Kubri's sign-in page is then on the internet: anyone who knows the address can open it, and scanners find such addresses within minutes. Only a paired phone with its passkey gets in, every session ends after 10 minutes, and Kubri stops it after 8 hours without a signed-in device. Funnel has to be allowed for your computer in your tailnet's access controls. While Kubri is on the internet, the dialog and the status bar say so in red. Turning the setting off again takes the address down at once.

Click **Start server**, or **Put it on the internet**. Kubri shows its address, such as `https://my-pc.my-tailnet.ts.net/`. If another service already uses port 443 in Tailscale, Kubri uses 8443 or 10000.

Remote access runs until you click **Stop server** or quit Kubri. The address goes away with it. While it runs, the status bar shows it and which devices are connected; click it to open the dialog again.

## Pairing a phone

1. In **Remote access**, click **Show a pairing code** and scan the QR code with the phone's camera. The code works once and for 2 minutes; **New code** makes another.
2. On the phone, check the device's name and tap **Ask to pair**. The phone shows six digits.
3. On the computer, Kubri asks whether to let the device in. Approve it only when both screens show the same digits, and choose what it may do:
   - **Look only**, the default: lists, details, YAML, logs and events. The values of Secrets only after Face ID or a fingerprint.
   - **Look and change**: also restart, scale, delete and shells. **Never change production** is on unless you turn it off.
   - **Contexts**: all of them, or only some.
4. On the phone, tap **Make a passkey**. The phone signs in with it.

The approval holds for 30 days. Once paired, open the address again on the phone, or add Kubri to its home screen, and sign in with the passkey.

## On the phone

Kubri on a phone shows the clusters you allowed, with the same lists and details as on your computer, laid out for a small screen, with buttons and text big enough for a finger. What differs:

- **Every change asks for the passkey.** Scaling, restarting, deleting, editing YAML, a shell, and showing the values of Secrets each open a sheet that says what you confirm. Cancel, and nothing happens.
- **Secrets show their size, not their values**, such as "hidden, 12 bytes". **Show values** shows them on this device for 5 minutes, after the passkey. To edit a Secret, show its values first.
- **What runs on the computer is not offered**: port-forwards, benchmarks, snapshots, plugins, the local terminal and kubeconfig files. Kubri's settings are changed at the computer, and so are columns, saved searches and read-only; on the phone, only its own colors and language change.
- **A shell has the keys a phone lacks**: a row below it with Esc, Tab, Ctrl+C, Ctrl+D and the arrows.
- **Guard rails stay.** Read-only and locked contexts stay that way. A device approved with **Never change production** cannot change a context or namespace marked as production. This keeps production safe from a slip, not from someone set on misusing the device: objects outside namespaces, such as a ClusterRoleBinding, reach every namespace. Give change rights only to devices you would trust with your laptop.
- **Sessions end.** With **Only my devices**, after 30 minutes without use and after 12 hours at the latest. On the internet, after 10 minutes. The phone then asks for the passkey again. Signing out starts the page over, so nothing of your clusters stays on it.

## Your devices

The **Remote access** dialog lists your paired devices, whether they are connected and when they were last seen. **Extend** approves a device for another 30 days. **Remove** signs it out at once; to use Kubri again, it has to be paired again.

**Activity → Devices** shows what your devices did, newest first: pairing, signing in and every change.

## How it is protected

- Kubri listens only on `127.0.0.1`; Tailscale forwards requests to it. Kubri answers only requests for its own address that Tailscale vouches for: from your own Tailscale account, or, while it is on the internet, marked as coming from there.
- A device gets in only with the one-time code from your screen and your approval at the computer, and then only with its passkey. The passkey never leaves the phone; Kubri keeps only its public key.
- The passkey confirms each change for exactly that request, so a stolen session cookie cannot change anything.
- A device never runs anything on your computer: every call is classified as reading, changing a cluster or using the computer, and the last kind is refused.

To report a way around one of these, see [SECURITY.md](../SECURITY.md).

## When something does not work

- **Tailscale is not installed, does not run or is signed out:** fix it on the computer, then click **Check again**.
- **HTTPS certificates are off:** turn them on in Tailscale's admin console, then check again.
- **Kubri may not publish with Tailscale yet** (Linux): run the command Kubri shows once.
- **Remote access over the internet is off:** turn it on in **Settings → Remote access**, or use **Only my devices**.
- **Funnel is not allowed for this computer:** allow it in your tailnet's access controls, or use **Only my devices**.
- **The phone says it cannot use passkeys here:** open the address in Safari, Chrome or Firefox. Some apps that scan QR codes open links in a browser of their own that cannot make passkeys.
- **The phone cannot reach the address with Only my devices:** turn on Tailscale on the phone, signed in with the same account as the computer.
