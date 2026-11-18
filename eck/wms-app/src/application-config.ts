import { defineApplication } from 'twenty-sdk/define';

import {
  APP_DESCRIPTION,
  APP_DISPLAY_NAME,
  APPLICATION_UNIVERSAL_IDENTIFIER,
  ENGINE_URL_VARIABLE_UNIVERSAL_IDENTIFIER,
} from 'src/constants/universal-identifiers';

export default defineApplication({
  universalIdentifier: APPLICATION_UNIVERSAL_IDENTIFIER,
  displayName: APP_DISPLAY_NAME,
  description: APP_DESCRIPTION,
  applicationVariables: {
    WMS_ENGINE_URL: {
      universalIdentifier: ENGINE_URL_VARIABLE_UNIVERSAL_IDENTIFIER,
      label: 'Warehouse service address',
      description:
        'Base address of the outside warehouse service the panel and the page read from, without a trailing slash',
      value: 'http://127.0.0.1:3470',
      isSecret: false,
    },
  },
});
