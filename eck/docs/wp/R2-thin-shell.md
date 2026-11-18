# R2  The thin shell: a warehouse panel inside a stock Twenty

Track: the reach (ARCHITECTURE section 12)    Depends on: R1    Executor: stronger worker

## Objective

Put a warehouse panel on a company's record page of an unmodified Twenty,
fed live by a service outside it - and establish, by running it, how that
service can know **who is asking**.

## Where R1 left it

`eck/docs/upstream/07-application-on-stock-production.md`. An application
installs with an API key; its objects, views, navigation and front
components work; a front component can `fetch` an outside origin that
answers with CORS, and that call is anonymous (`Origin: null`, no
credentials). Logic functions never run on a default installation, so
nothing of ours executes on their server. Three things were left open
(its "Not determined", items 1 to 3); they are this package's questions.

## Read first

- `eck/docs/upstream/07-application-on-stock-production.md` - all of it,
  including "Reproducing it": the Windows preload, the CLI commands, the
  clean-up.
- `eck/docs/upstream/03-extensibility-and-velocity.md` - the application
  platform and the OAuth endpoints.
- `eck/docs/ARCHITECTURE.md` - section 12.
- Upstream, as reference: `packages/twenty-docs/developers/extend/apps/`,
  `packages/twenty-sdk/src/sdk/front-component/`,
  `packages/twenty-apps/examples/postcard/`,
  `packages/twenty-apps/internal/real-estate/src/page-layouts/`. Never a file
  marked `/* @license Enterprise */`.
- `C:\Users\Dmytro\twenty-crm-r1\wms-probe` - R1's application, as a starting
  point.

## Question 1 - who is asking

A panel that shows a company's devices and repairs must not answer an
anonymous caller. Find out which of these work on the reference stack, and
for each one that does, what exactly the outside service learns and how it
can check it. Each answer is a run, saved with its evidence.

| | Mechanism | What to establish |
|---|---|---|
| a | The viewing member's Twenty token, forwarded | Can component code read the token `RestApiClient` uses? If it can: what does that token allow (it is the member's whole session - say so plainly), how long does it live, and can an outside service verify it by calling the Twenty server back (`currentUser`, `currentWorkspace`)? |
| b | The application's own token | `TWENTY_APP_ACCESS_TOKEN` is injected for the application's routes. Can component code read it? What does it identify - the application and workspace, or also the member? What may it do on Twenty's API when an outside service calls back with it? |
| c | OAuth | Twenty has `/oauth/*` endpoints for applications. Can an outside service be an OAuth client of a self-hosted Twenty, so that a member authorises it once and it receives a token bound to member and workspace, with scopes? What must the operator or the member do? |
| d | Anything Twenty signs for third parties | An identity assertion, a signed context, a webhook signature usable the other way round. |

For each: works / does not / partly; the narrowest thing that proves member
and workspace; what a compromised outside service would then hold. Do not
recommend - report. The choice is a security decision and is the
supervisor's.

The other lane needs no answer to this question and is already known to
work: an outside service that holds a workspace API key writes warehouse
records **into** Twenty, and the panel reads them from Twenty as the viewing
member, under Twenty's own permissions. Build the demonstration so that both
lanes are visible side by side (below).

## Question 2 - a panel on a standard object's record page

Can an application add a front-component widget to the record page of
`company`? How does it merge with the page layout the workspace already has -
a new tab, a replaced layout, a second layout the member must pick? What
does the member see before and after install, and after uninstall? What
context does the component receive (the record's id, the object)?

## Question 3 - building on Linux

Upstream supports building applications on macOS and Linux only. If a Linux
environment is available to you without installing system software (a WSL
distribution with Node, a container runtime), build the same application
there and report whether the manifest matches the one the Windows workaround
produces. If none is available, say so and leave it; do not set one up.

## The demonstration

1. **A stand-in for our engine**: one small HTTP program, in
   `eck/wms-app/stand-in/`, no framework needed. It serves fixed warehouse
   data for a few of the seeded companies - devices with serial number, model
   and status; open repairs; stock of spare parts - on
   `GET /v1/companies/<twenty company id>/warehouse`, answers CORS for
   `Origin: null`, and logs each call with what it could establish about the
   caller. It listens on the loopback interface.
2. **The application**, in `eck/wms-app/` (MIT, like upstream's own - put the
   licence file there):
   - an object `device` related to `company`, as in R1 - the "written into
     Twenty" lane, with a few records created through the API;
   - a **warehouse panel on the company record page**: the company's devices
     from Twenty (lane one) beside the live answer of the stand-in for the
     same company (lane two), each marked with where it came from, and a
     clear state when the outside service is unreachable or refuses;
   - a **warehouse page** in the navigation: the same service's overview.
   - the service's address comes from an application variable, not from the
     source.
3. **No logic function** is part of it: they do not run where this is meant
   to be installed.

The panel is meant to be shown to people who know Twenty. It should look
like it belongs: use the SDK's own components and spacing, no decoration.

## Access

As in R1: the stack on `http://127.0.0.1:3410` through the supervisor's
tunnel; the API key from the file the supervisor names, never printed or
written into the repository; the seeded demo sign-in for the browser. The
stand-in runs on this machine. Do not change the stack's configuration.

## Deliverable

```
eck/wms-app/                                    the application and the stand-in
eck/docs/upstream/09-thin-shell-observed.md     the three questions, answered with evidence
```

and screenshots of the panel and the page (their paths in the report; not
committed if they show anything but seeded demo data).

## Acceptance

The application installs on the reference stack from a clean state with the
documented commands, the panel renders on a seeded company's record page
with both lanes filled, the stand-in's log shows the calls, and uninstalling
leaves the workspace as it was (verify as R1 did). `check-fork-diff.sh`
passes.

## Out of scope

The real WMS behind the stand-in. Choosing the identity mechanism. Publishing
the application anywhere. Contacting upstream. Remote objects.
