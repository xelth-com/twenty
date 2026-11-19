import {
  defineNavigationMenuItem,
  NavigationMenuItemType,
} from 'twenty-sdk/define';

import {
  DEVICE_NAV_ITEM_UNIVERSAL_IDENTIFIER,
  DEVICE_VIEW_UNIVERSAL_IDENTIFIER,
} from 'src/constants/universal-identifiers';

export default defineNavigationMenuItem({
  universalIdentifier: DEVICE_NAV_ITEM_UNIVERSAL_IDENTIFIER,
  name: 'Devices',
  icon: 'IconDevices',
  position: 0,
  type: NavigationMenuItemType.VIEW,
  viewUniversalIdentifier: DEVICE_VIEW_UNIVERSAL_IDENTIFIER,
});
