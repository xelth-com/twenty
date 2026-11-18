import {
  defineNavigationMenuItem,
  NavigationMenuItemType,
} from 'twenty-sdk/define';

import {
  APP_DISPLAY_NAME,
  WAREHOUSE_NAV_ITEM_UNIVERSAL_IDENTIFIER,
  WAREHOUSE_PAGE_LAYOUT_UNIVERSAL_IDENTIFIER,
} from 'src/constants/universal-identifiers';

export default defineNavigationMenuItem({
  universalIdentifier: WAREHOUSE_NAV_ITEM_UNIVERSAL_IDENTIFIER,
  name: APP_DISPLAY_NAME,
  icon: 'IconBuildingWarehouse',
  position: -1,
  type: NavigationMenuItemType.PAGE_LAYOUT,
  pageLayoutUniversalIdentifier: WAREHOUSE_PAGE_LAYOUT_UNIVERSAL_IDENTIFIER,
});
