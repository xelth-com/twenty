import { defineView } from 'twenty-sdk/define';

import {
  DEVICE_MODEL_FIELD_UNIVERSAL_IDENTIFIER,
  DEVICE_OBJECT_UNIVERSAL_IDENTIFIER,
  DEVICE_SERIAL_FIELD_UNIVERSAL_IDENTIFIER,
  DEVICE_STATUS_FIELD_UNIVERSAL_IDENTIFIER,
  DEVICE_VIEW_UNIVERSAL_IDENTIFIER,
} from 'src/constants/universal-identifiers';

export default defineView({
  universalIdentifier: DEVICE_VIEW_UNIVERSAL_IDENTIFIER,
  name: 'All devices',
  objectUniversalIdentifier: DEVICE_OBJECT_UNIVERSAL_IDENTIFIER,
  icon: 'IconList',
  position: 0,
  fields: [
    {
      universalIdentifier: '846a5e97-0440-4f28-84ed-aa3fff1289a6',
      fieldMetadataUniversalIdentifier: DEVICE_SERIAL_FIELD_UNIVERSAL_IDENTIFIER,
      position: 0,
      isVisible: true,
      size: 200,
    },
    {
      universalIdentifier: 'fad93e79-e885-4027-a24a-a17a6703f96c',
      fieldMetadataUniversalIdentifier: DEVICE_MODEL_FIELD_UNIVERSAL_IDENTIFIER,
      position: 1,
      isVisible: true,
      size: 160,
    },
    {
      universalIdentifier: '9e976c78-5878-4d08-b28f-58fc71be1717',
      fieldMetadataUniversalIdentifier: DEVICE_STATUS_FIELD_UNIVERSAL_IDENTIFIER,
      position: 2,
      isVisible: true,
      size: 140,
    },
  ],
});
