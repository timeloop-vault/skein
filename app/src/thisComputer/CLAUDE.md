# app/src/thisComputer

"This computer accepts connections" (#1210): the shared status of the LOCAL
daemon, its status bar segment and its notices.

- Only the local daemon counts: commands send no `daemon`, and events of other
  daemons are dropped (`api.ts`).
- One store (`acceptStore.ts` + `appAcceptStore.ts`) for every reader. The
  daemon announces no device connect or disconnect, so it polls while the state
  is not off.
- The two notices (turned on, device paired) are security notices: sent whatever
  `notifyOs` says. A device name comes from the other device, so it is cleaned.
- `OpenPairing.pairing` is a secret: never log it.
- Turning on always confirms. Only a private overlay address is ever
  preselected; all addresses is never chosen for the user.
- Skein adds no firewall rule; `FirewallCard` only shows the command.
