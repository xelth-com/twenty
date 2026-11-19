// stand-ins for the framework classes the real RestApiFindManyHandler imports (only its pure methods are used)
export class RestApiBaseHandler {}
export type PageInfo = unknown;
export class CommonFindManyQueryRunnerService {}
export const workspaceQueryRunnerRestApiExceptionHandler = (e: unknown) => { throw e; };
