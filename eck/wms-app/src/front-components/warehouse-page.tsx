import { defineFrontComponent } from 'twenty-sdk/define';
import { AppPath, navigate } from 'twenty-sdk/front-component';
import { useEffect, useState } from 'react';
import { Section } from 'twenty-ui/components/layout';
import { Text } from 'twenty-ui/primitives/typography';
import { useTheme } from 'twenty-ui/theme';

import { WAREHOUSE_PAGE_FRONT_COMPONENT_UNIVERSAL_IDENTIFIER } from 'src/constants/universal-identifiers';
import {
  callEngine,
  type EngineFailure,
  type EngineOverview,
  failureOf,
  isOverview,
} from 'src/lib/warehouse-client';
import { callerLine, Footnote, Grid, Muted, Notice, SourceTag } from 'src/lib/ui';

// The warehouse service's overview: one row per company it knows. A row opens
// the company in Twenty, where the Warehouse tab shows the detail.
const WarehousePage = () => {
  const theme = useTheme();
  const [state, setState] = useState<
    EngineOverview | EngineFailure | 'loading'
  >('loading');

  useEffect(() => {
    callEngine<EngineOverview>('/v1/overview', isOverview)
      .then(setState)
      .catch((e) => setState(failureOf(e)));
  }, []);

  const overview = state !== 'loading' && 'companies' in state ? state : null;
  const failure = state !== 'loading' && 'kind' in state ? state : null;

  return (
    <div style={{ padding: theme.spacing[4] }}>
      <Section.Root fullWidth>
        <Section.Header
          title="Warehouse"
          description="Companies the warehouse service holds devices, repairs or spare parts for."
          actions={<SourceTag label="From the warehouse service" color="blue" />}
        />
        {state === 'loading' && <Muted>Loading...</Muted>}
        {failure && <Notice failure={failure} />}
        {overview && (
          <Grid
            columns="2fr 0.8fr 0.8fr 0.8fr 0.8fr"
            header={['Company', 'Devices', 'In repair', 'Open repairs', 'Spare parts']}
            rows={overview.companies.map((c) => [
              <span
                key={c.companyId}
                role="link"
                tabIndex={0}
                style={{ cursor: 'pointer' }}
                onClick={() =>
                  navigate(AppPath.RecordShowPage, {
                    objectNameSingular: 'company',
                    objectRecordId: c.companyId,
                  })
                }
              >
                <Text size="md" weight="medium" color="primary">
                  {c.companyName}
                </Text>
              </span>,
              c.devices,
              c.devicesInRepair,
              c.openRepairs,
              c.spareParts,
            ])}
            empty="The warehouse service returned no companies."
          />
        )}
        {overview && <Footnote>{callerLine(overview.caller)}</Footnote>}
      </Section.Root>
    </div>
  );
};

export default defineFrontComponent({
  universalIdentifier: WAREHOUSE_PAGE_FRONT_COMPONENT_UNIVERSAL_IDENTIFIER,
  name: 'Warehouse page',
  description: "The warehouse service's overview of its companies",
  component: WarehousePage,
});
