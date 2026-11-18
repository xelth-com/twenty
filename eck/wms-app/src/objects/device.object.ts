import { defineObject, FieldType } from 'twenty-sdk/define';

import {
  DEVICE_MODEL_FIELD_UNIVERSAL_IDENTIFIER,
  DEVICE_OBJECT_UNIVERSAL_IDENTIFIER,
  DEVICE_SERIAL_FIELD_UNIVERSAL_IDENTIFIER,
  DEVICE_STATUS_FIELD_UNIVERSAL_IDENTIFIER,
} from 'src/constants/universal-identifiers';

export default defineObject({
  universalIdentifier: DEVICE_OBJECT_UNIVERSAL_IDENTIFIER,
  nameSingular: 'device',
  namePlural: 'devices',
  labelSingular: 'Device',
  labelPlural: 'Devices',
  description: 'A warehouse device',
  icon: 'IconDevices',
  labelIdentifierFieldMetadataUniversalIdentifier:
    DEVICE_SERIAL_FIELD_UNIVERSAL_IDENTIFIER,
  fields: [
    {
      universalIdentifier: DEVICE_SERIAL_FIELD_UNIVERSAL_IDENTIFIER,
      type: FieldType.TEXT,
      name: 'serialNumber',
      label: 'Serial number',
      icon: 'IconBarcode',
    },
    {
      universalIdentifier: DEVICE_MODEL_FIELD_UNIVERSAL_IDENTIFIER,
      type: FieldType.TEXT,
      name: 'model',
      label: 'Model',
      icon: 'IconAbc',
    },
    {
      universalIdentifier: DEVICE_STATUS_FIELD_UNIVERSAL_IDENTIFIER,
      type: FieldType.SELECT,
      name: 'status',
      label: 'Status',
      icon: 'IconProgress',
      defaultValue: `'IN_STOCK'`,
      options: [
        {
          id: 'b95918b4-79a7-4b06-b349-e8d1635234bd',
          value: 'IN_STOCK',
          label: 'In stock',
          position: 0,
          color: 'green',
        },
        {
          id: '7ec0dc25-020f-4ff7-92f1-278a70f5af15',
          value: 'IN_REPAIR',
          label: 'In repair',
          position: 1,
          color: 'orange',
        },
        {
          id: '31b65764-8ecc-4fda-9a03-0f2ab15d3ef4',
          value: 'SHIPPED',
          label: 'Shipped',
          position: 2,
          color: 'blue',
        },
      ],
    },
  ],
});
