import React, { useState } from "react";
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  CircularProgress,
  Divider,
  Grid,
  Stack,
  TextField,
  Typography,
} from "@mui/material";
import { Policy as RetentionIcon, Preview as PreviewIcon } from "@mui/icons-material";

import { useTranslation } from "../../../../i18n";
import { errorMessage } from "../../../../utils/errorMessage";
import { getRetentionPreview } from "../../../admin/system/api";
import type { RetentionPreviewResponse } from "../../../admin/system/types";

interface DataRetentionCardProps {
  isAdmin: boolean;
  ekycRetentionDays: number;
  onEkycRetentionDaysChange: React.Dispatch<React.SetStateAction<number>>;
  inactiveGuestRetentionDays: number;
  onInactiveGuestRetentionDaysChange: React.Dispatch<React.SetStateAction<number>>;
  auditLogRetentionMonths: number;
  onAuditLogRetentionMonthsChange: React.Dispatch<React.SetStateAction<number>>;
}

function parseNonNegativeInt(raw: string): number {
  const parsed = Number.parseInt(raw, 10);
  if (!Number.isFinite(parsed) || parsed < 0) return 0;
  return parsed;
}

/**
 * PDPA automated data retention configuration and dry-run eligibility preview.
 */
export function DataRetentionCard({
  isAdmin,
  ekycRetentionDays,
  onEkycRetentionDaysChange,
  inactiveGuestRetentionDays,
  onInactiveGuestRetentionDaysChange,
  auditLogRetentionMonths,
  onAuditLogRetentionMonthsChange,
}: DataRetentionCardProps) {
  const { t } = useTranslation("admin");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [preview, setPreview] = useState<RetentionPreviewResponse | null>(null);

  const handleRunPreview = async () => {
    setPreviewLoading(true);
    setPreviewError(null);
    try {
      const result = await getRetentionPreview();
      setPreview(result);
    } catch (err) {
      setPreviewError(errorMessage(err, t("settings.retention.previewError")));
    } finally {
      setPreviewLoading(false);
    }
  };

  return (
    <Card sx={{ mb: 3 }}>
      <CardContent>
        <Box sx={{ display: "flex", alignItems: "center", mb: 2 }}>
          <RetentionIcon sx={{ mr: 1, color: "primary.main" }} />
          <Typography variant="h6" component="h2">
            {t("settings.retention.title")}
          </Typography>
        </Box>
        <Divider sx={{ mb: 2 }} />
        <Typography variant="body2" sx={{ color: "text.secondary", mb: 3 }}>
          {t("settings.retention.subtitle")}
        </Typography>

        <Grid container spacing={3}>
          <Grid size={{ xs: 12, md: 4 }}>
            <TextField
              fullWidth
              type="number"
              label={t("settings.retention.ekycDays")}
              value={ekycRetentionDays}
              onChange={(e) => onEkycRetentionDaysChange(parseNonNegativeInt(e.target.value))}
              helperText={t("settings.retention.ekycDaysHint")}
              disabled={!isAdmin}
              slotProps={{
                htmlInput: { min: 0, max: 3650, step: 1 },
              }}
            />
          </Grid>

          <Grid size={{ xs: 12, md: 4 }}>
            <TextField
              fullWidth
              type="number"
              label={t("settings.retention.inactiveGuestDays")}
              value={inactiveGuestRetentionDays}
              onChange={(e) =>
                onInactiveGuestRetentionDaysChange(parseNonNegativeInt(e.target.value))
              }
              helperText={t("settings.retention.inactiveGuestDaysHint")}
              disabled={!isAdmin}
              slotProps={{
                htmlInput: { min: 0, max: 3650, step: 1 },
              }}
            />
          </Grid>

          <Grid size={{ xs: 12, md: 4 }}>
            <TextField
              fullWidth
              type="number"
              label={t("settings.retention.auditLogMonths")}
              value={auditLogRetentionMonths}
              onChange={(e) =>
                onAuditLogRetentionMonthsChange(parseNonNegativeInt(e.target.value))
              }
              helperText={t("settings.retention.auditLogMonthsHint")}
              disabled={!isAdmin}
              slotProps={{
                htmlInput: { min: 0, max: 120, step: 1 },
              }}
            />
          </Grid>
        </Grid>

        {isAdmin && (
          <Stack spacing={2} sx={{ mt: 3 }}>
            <Box>
              <Button
                variant="outlined"
                startIcon={previewLoading ? <CircularProgress size={16} /> : <PreviewIcon />}
                onClick={() => void handleRunPreview()}
                disabled={previewLoading}
              >
                {t("settings.retention.previewButton")}
              </Button>
            </Box>

            {previewError && <Alert severity="error">{previewError}</Alert>}

            {preview && (
              <Alert severity="info">
                {t("settings.retention.previewSummary", {
                  ekyc: preview.ekyc_eligible_count,
                  guests: preview.inactive_guests_eligible_count,
                  partitions: preview.audit_partitions_eligible_count,
                })}
              </Alert>
            )}
          </Stack>
        )}
      </CardContent>
    </Card>
  );
}

export default DataRetentionCard;
