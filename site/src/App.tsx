import { MotionConfig } from 'motion/react';
import { Navbar } from './components/Navbar';
import { HeroStage } from './components/HeroStage';
import { SpeedCompare } from './components/SpeedCompare';
import { ArchitectureFlow } from './components/ArchitectureFlow';
import { FeatureCraft } from './components/FeatureCraft';
import { FooterCta } from './components/FooterCta';

export function App() {
  return (
    <MotionConfig reducedMotion="user">
      <div className="min-h-screen overflow-x-clip bg-[#08090B] text-[#F4F6FB]">
        <Navbar />
        <main>
          <HeroStage />
          <SpeedCompare />
          <ArchitectureFlow />
          <FeatureCraft />
        </main>
        <FooterCta />
      </div>
    </MotionConfig>
  );
}

export default App;
