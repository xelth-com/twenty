import {
  definePageLayoutTab,
  PageLayoutTabLayoutMode,
  STANDARD_PAGE_LAYOUT_UNIVERSAL_IDENTIFIERS,
} from 'twenty-sdk/define';

import {
  COMPANY_PANEL_TAB_UNIVERSAL_IDENTIFIER,
  COMPANY_PANEL_WIDGET_UNIVERSAL_IDENTIFIER,
  PANEL_FRONT_COMPONENT_UNIVERSAL_IDENTIFIER,
} from 'src/constants/universal-identifiers';

// Adds one tab to Twenty's own company record page. The page itself stays
// Twenty's: this application does not own it and does not replace it.
export default definePageLayoutTab({
  universalIdentifier: COMPANY_PANEL_TAB_UNIVERSAL_IDENTIFIER,
  pageLayoutUniversalIdentifier:
    STANDARD_PAGE_LAYOUT_UNIVERSAL_IDENTIFIERS.companyRecordPage
      .universalIdentifier,
  title: 'Warehouse',
  position: 80,
  icon: 'IconBuildingWarehouse',
  layoutMode: PageLayoutTabLayoutMode.VERTICAL_LIST,
  widgets: [
    {
      universalIdentifier: COMPANY_PANEL_WIDGET_UNIVERSAL_IDENTIFIER,
      title: 'Warehouse',
      type: 'FRONT_COMPONENT',
      configuration: {
        configurationType: 'FRONT_COMPONENT',
        frontComponentUniversalIdentifier:
          PANEL_FRONT_COMPONENT_UNIVERSAL_IDENTIFIER,
      },
    },
  ],
});
