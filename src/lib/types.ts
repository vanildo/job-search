export const STATUSES = ["Saved", "Applied", "Screening", "Interview", "Offer", "Rejected", "Withdrawn", "Ghosted"] as const;

export type App = {
  id: number;
  company: string;
  position: string;
  url: string | null;
  source: string;
  status: string;
  salary: string | null;
  location: string | null;
  notes: string | null;
  job_description: string | null;
  applied_at: string | null;
  created_at: string;
  updated_at: string;
};

export type StatusChange = { status: string; changed_at: string };
