import {
  defineFrontComponent,
  PageLayoutType,
  STANDARD_OBJECT_UNIVERSAL_IDENTIFIERS,
} from 'twenty-sdk/define';
import { useSelectedRecordIds } from 'twenty-sdk/front-component';
import { useEffect, useState } from 'react';
import { RestApiClient } from 'twenty-client-sdk/rest';
import { Section } from 'twenty-ui/components/layout';
import { Text } from 'twenty-ui/primitives/typography';
import { useTheme } from 'twenty-ui/theme';

import { PANEL_FRONT_COMPONENT_UNIVERSAL_IDENTIFIER } from 'src/constants/universal-identifiers';
import {
  callEngine,
  type EngineCompanyAnswer,
  type EngineDevice,
  type EngineFailure,
  failureOf,
  isCompanyAnswer,
} from 'src/lib/warehouse-client';
import {
  callerLine,
  Footnote,
  Grid,
  Muted,
  Notice,
  SourceTag,
  StatusCell,
} from 'src/lib/ui';

type TwentyDevice = {
  id: string;
  serialNumber: string;
  model: string;
  status: EngineDevice['status'];
};

// Lane one: devices written into Twenty, read from Twenty as the viewing member.
// Lane two: the live answer of the outside warehouse service for the same company.
const WarehousePanel = () => {
  const theme = useTheme();
  const selected = useSelectedRecordIds();
  const companyId = selected.length === 1 ? selected[0] : null;

  const [twenty, setTwenty] = useState<TwentyDevice[] | 'loading' | 'error'>(
    'loading',
  );
  const [engine, setEngine] = useState<
    EngineCompanyAnswer | EngineFailure | 'loading'
  >('loading');

  useEffect(() => {
    if (!companyId) return;
    setTwenty('loading');
    setEngine('loading');

    new RestApiClient()
      .get<{ data: { devices: TwentyDevice[] } }>('/rest/devices', {
        query: { filter: `companyId[eq]:${companyId}`, limit: 60 },
      })
      .then((r) => setTwenty(r.data.devices))
      .catch(() => setTwenty('error'));

    callEngine<EngineCompanyAnswer>(
      `/v1/companies/${companyId}/warehouse`,
      isCompanyAnswer,
    )
      .then(setEngine)
      .catch((e) => setEngine(failureOf(e)));
  }, [companyId]);

  if (!companyId) return <Muted>Open a single company to see its warehouse.</Muted>;

  const answer =
    engine !== 'loading' && 'devices' in engine ? engine : null;
  const failure =
    engine !== 'loading' && 'kind' in engine ? engine : null;

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: theme.spacing[6],
        padding: theme.spacing[4],
      }}
    >
      <Section.Root fullWidth>
        <Section.Header
          title="Devices in Twenty"
          description="Records of the Device object, read from Twenty with your permissions."
          actions={<SourceTag label="From Twenty" color="gray" />}
        />
        {twenty === 'loading' && <Muted>Loading...</Muted>}
        {twenty === 'error' && (
          <Muted>Twenty did not return the devices of this company.</Muted>
        )}
        {Array.isArray(twenty) && (
          <Grid
            columns="1.4fr 1.2fr 1fr"
            header={['Serial number', 'Model', 'Status']}
            rows={twenty.map((d) => [
              d.serialNumber,
              d.model,
              <StatusCell key={d.id} status={d.status} />,
            ])}
            empty="No devices written into Twenty for this company."
          />
        )}
      </Section.Root>

      <Section.Root fullWidth>
        <Section.Header
          title="Warehouse, live"
          description="Answered by the warehouse service when this page opened. Nothing of it is stored in Twenty."
          actions={<SourceTag label="From the warehouse service" color="blue" />}
        />
        {engine === 'loading' && <Muted>Loading...</Muted>}
        {failure && <Notice failure={failure} />}
        {answer && !answer.known && (
          <Muted>The warehouse service has no record of this company.</Muted>
        )}
        {answer && answer.known && (
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: theme.spacing[4],
            }}
          >
            <Text size="md" weight="medium" color="primary">
              Devices
            </Text>
            <Grid
              columns="1.4fr 1.2fr 1fr"
              header={['Serial number', 'Model', 'Status']}
              rows={answer.devices.map((d) => [
                d.serialNumber,
                d.model,
                <StatusCell key={d.serialNumber} status={d.status} />,
              ])}
              empty="No devices."
            />
            <Text size="md" weight="medium" color="primary">
              Open repairs
            </Text>
            <Grid
              columns="1.2fr 1fr 1fr 2fr"
              header={['Ticket', 'Serial number', 'State', 'Summary']}
              rows={answer.repairs.map((r) => [
                r.ticket,
                r.serialNumber,
                r.state,
                r.summary,
              ])}
              empty="No open repairs."
            />
            <Text size="md" weight="medium" color="primary">
              Spare parts in stock
            </Text>
            <Grid
              columns="1fr 2fr 0.6fr 0.8fr"
              header={['SKU', 'Part', 'Quantity', 'Location']}
              rows={answer.spareParts.map((p) => [
                p.sku,
                p.name,
                p.quantity,
                p.location,
              ])}
              empty="No spare parts."
            />
          </div>
        )}
        {answer && <Footnote>{callerLine(answer.caller)}</Footnote>}
      </Section.Root>
    </div>
  );
};

export default defineFrontComponent({
  universalIdentifier: PANEL_FRONT_COMPONENT_UNIVERSAL_IDENTIFIER,
  name: 'Warehouse panel',
  description:
    "A company's devices from Twenty beside the live answer of the warehouse service",
  component: WarehousePanel,
  widgetAvailability: {
    pageLayoutType: PageLayoutType.RECORD_PAGE,
    objectUniversalIdentifiers: [
      STANDARD_OBJECT_UNIVERSAL_IDENTIFIERS.company.universalIdentifier,
    ],
  },
});
