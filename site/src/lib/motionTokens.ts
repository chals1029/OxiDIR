export const EASE_OUT_STRONG = [0.23, 1, 0.32, 1] as const;
export const EASE_IN_OUT = [0.77, 0, 0.175, 1] as const;
export const EASE_DRAWER = [0.32, 0.72, 0, 1] as const;

export const UI_FAST = {
  duration: 0.17,
  ease: EASE_OUT_STRONG,
} as const;

export const SPRING_BAR = {
  type: 'spring' as const,
  stiffness: 420,
  damping: 30,
};

export const SPRING_EMBLEM = {
  type: 'spring' as const,
  stiffness: 340,
  damping: 22,
};

export const SPRING_SNAP = {
  type: 'spring' as const,
  stiffness: 460,
  damping: 34,
};

export const SPRING_SPOTLIGHT = {
  stiffness: 180,
  damping: 28,
};

export const COMPARE_REFERENCE_TRANSITION = {
  duration: 0.72,
  ease: EASE_OUT_STRONG,
};

export const REDUCED_INSTANT = {
  duration: 0.01,
};
