import type { ReactNode } from 'react';
import { InlineBanner } from 'twenty-ui/components/feedback';
import { Status, Tag } from 'twenty-ui/primitives/data-display';
import { Text } from 'twenty-ui/primitives/typography';
import { useTheme } from 'twenty-ui/theme';

import {
  describeFailure,
  type EngineCaller,
  type EngineDevice,
  type EngineFailure,
  STATUS_COLOR,
  STATUS_LABEL,
} from 'src/lib/warehouse-client';

// Small building blocks over Twenty's own components. No custom colours or fonts:
// spacing, borders and text come from the theme tokens.

export const Notice = ({ failure }: { failure: EngineFailure }) => (
  <InlineBanner
    status={failure.kind === 'refused' ? 'error' : 'warning'}
    variant="soft"
  >
    {describeFailure(failure)}
  </InlineBanner>
);

export const Muted = ({ children }: { children: ReactNode }) => (
  <Text size="sm" color="tertiary">
    {children}
  </Text>
);

// A line of small print under a block, kept apart from it.
export const Footnote = ({ children }: { children: ReactNode }) => {
  const theme = useTheme();
  return (
    <div style={{ marginTop: theme.spacing[2] }}>
      <Muted>{children}</Muted>
    </div>
  );
};

export const SourceTag = ({
  label,
  color,
}: {
  label: string;
  color: 'gray' | 'blue';
}) => <Tag color={color}>{label}</Tag>;

export const StatusCell = ({ status }: { status: EngineDevice['status'] }) => (
  <Status color={STATUS_COLOR[status]}>{STATUS_LABEL[status]}</Status>
);

// A plain grid: one header row, then one row per record, hairlines between.
export const Grid = ({
  columns,
  header,
  rows,
  empty,
}: {
  columns: string;
  header: string[];
  rows: ReactNode[][];
  empty: string;
}) => {
  const theme = useTheme();
  if (rows.length === 0) return <Muted>{empty}</Muted>;
  const cell = {
    padding: `${theme.spacing[2]} ${theme.spacing[2]}`,
    display: 'flex',
    alignItems: 'center',
    minWidth: 0,
  } as const;
  return (
    <div
      style={{
        display: 'grid',
        gridTemplateColumns: columns,
        border: `1px solid ${theme.border.color.medium}`,
        borderRadius: theme.border.radius.sm,
        overflow: 'hidden',
      }}
    >
      {header.map((h) => (
        <div
          key={h}
          style={{
            ...cell,
            background: theme.background.secondary,
            borderBottom: `1px solid ${theme.border.color.medium}`,
          }}
        >
          <Text size="sm" weight="medium" color="secondary">
            {h}
          </Text>
        </div>
      ))}
      {rows.map((row, i) =>
        row.map((value, j) => (
          <div
            key={`${i}-${j}`}
            style={{
              ...cell,
              borderBottom:
                i === rows.length - 1
                  ? undefined
                  : `1px solid ${theme.border.color.light}`,
            }}
          >
            {typeof value === 'string' || typeof value === 'number' ? (
              <Text size="md" color="primary" truncate>
                {value}
              </Text>
            ) : (
              value
            )}
          </div>
        )),
      )}
    </div>
  );
};

export const callerLine = (caller: EngineCaller): string =>
  caller.verified
    ? `Answered for ${caller.email}, verified by Twenty.`
    : `Caller not established (${caller.reason}).`;
