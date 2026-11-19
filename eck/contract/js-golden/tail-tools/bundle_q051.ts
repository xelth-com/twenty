// Entry point for Q-051 (rest find-many envelope): the real handler class (its private methods are called on a
// prototype-only instance) and pickRestResponseFields.
import 'reflect-metadata';
import { RestApiFindManyHandler } from 'src/engine/api/rest/core/handlers/rest-api-find-many.handler';
import { pickRestResponseFields } from 'src/engine/api/rest/core/utils/pick-rest-response-fields.util';
export { RestApiFindManyHandler, pickRestResponseFields };
