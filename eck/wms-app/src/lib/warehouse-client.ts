import { getApplicationVariable } from 'twenty-sdk/front-component';

// What the outside warehouse service answers. The service is not Twenty: its
// address comes from the application variable WMS_ENGINE_URL, not from the source.
export type EngineDevice = {
  serialNumber: string;
  model: string;
  status: 'IN_STOCK' | 'IN_REPAIR' | 'SHIPPED';
};
export type EngineRepair = {
  ticket: string;
  serialNumber: string;
  openedAt: string;
  state: string;
  summary: string;
};
export type EngineSparePart = {
  sku: string;
  name: string;
  quantity: number;
  location: string;
};
export type EngineCaller =
  | { verified: true; userId: string; email: string; workspaceName: string }
  | { verified: false; reason: string };

export type EngineCompanyAnswer = {
  generatedAt: string;
  caller: EngineCaller;
  known: boolean;
  devices: EngineDevice[];
  repairs: EngineRepair[];
  spareParts: EngineSparePart[];
};
export type EngineOverviewRow = {
  companyId: string;
  companyName: string;
  devices: number;
  devicesInRepair: number;
  openRepairs: number;
  spareParts: number;
};
export type EngineOverview = {
  generatedAt: string;
  caller: EngineCaller;
  companies: EngineOverviewRow[];
};

// Three outcomes the screens tell apart.
export type EngineFailure =
  | { kind: 'not-configured' }
  | { kind: 'unreachable'; address: string }
  | { kind: 'refused'; address: string; status: number; reason: string };

export class EngineError extends Error {
  failure: EngineFailure;
  constructor(failure: EngineFailure) {
    super(failure.kind);
    this.failure = failure;
  }
}

const callerToken = (): string | undefined =>
  (globalThis as { process?: { env?: Record<string, string | undefined> } })
    .process?.env?.TWENTY_APP_ACCESS_TOKEN;

// The component sends the token Twenty gave it for the viewing member. The
// service cannot read it as proof by itself: it asks Twenty (see docs/upstream/09).
// `isExpected` guards the shape: whatever answers on that address, the screens
// show a notice instead of nothing when it is not the warehouse service.
export const callEngine = async <T>(
  path: string,
  isExpected: (body: unknown) => body is T,
): Promise<T> => {
  const base = getApplicationVariable('WMS_ENGINE_URL')?.replace(/\/+$/, '');
  if (!base) throw new EngineError({ kind: 'not-configured' });

  const token = callerToken();
  let response: Response;
  try {
    response = await fetch(`${base}${path}`, {
      headers: token ? { Authorization: `Bearer ${token}` } : {},
    });
  } catch {
    throw new EngineError({ kind: 'unreachable', address: base });
  }

  if (!response.ok) {
    let reason = response.statusText;
    try {
      const body = (await response.json()) as { error?: string; reason?: string };
      reason = [body.error, body.reason].filter(Boolean).join(': ') || reason;
    } catch {
      // the body was not JSON; keep the status text
    }
    throw new EngineError({
      kind: 'refused',
      address: base,
      status: response.status,
      reason,
    });
  }
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    body = null;
  }
  if (!isExpected(body)) {
    throw new EngineError({
      kind: 'refused',
      address: base,
      status: response.status,
      reason: 'the answer is not what the warehouse service sends',
    });
  }
  return body;
};

const isObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null;
export const isCompanyAnswer = (v: unknown): v is EngineCompanyAnswer =>
  isObject(v) && Array.isArray(v.devices) && Array.isArray(v.repairs) && Array.isArray(v.spareParts) && isObject(v.caller);
export const isOverview = (v: unknown): v is EngineOverview =>
  isObject(v) && Array.isArray(v.companies) && isObject(v.caller);

export const describeFailure = (failure: EngineFailure): string => {
  switch (failure.kind) {
    case 'not-configured':
      return 'The warehouse service address is not set. Set WMS_ENGINE_URL in the application settings.';
    case 'unreachable':
      return `The warehouse service at ${failure.address} is not reachable.`;
    case 'refused':
      return `The warehouse service at ${failure.address} refused the request (${failure.status}${failure.reason ? `: ${failure.reason}` : ''}).`;
  }
};

export const failureOf = (error: unknown): EngineFailure =>
  error instanceof EngineError
    ? error.failure
    : { kind: 'unreachable', address: 'unknown' };

export const STATUS_LABEL: Record<EngineDevice['status'], string> = {
  IN_STOCK: 'In stock',
  IN_REPAIR: 'In repair',
  SHIPPED: 'Shipped',
};
export const STATUS_COLOR: Record<EngineDevice['status'], 'green' | 'orange' | 'blue'> = {
  IN_STOCK: 'green',
  IN_REPAIR: 'orange',
  SHIPPED: 'blue',
};
