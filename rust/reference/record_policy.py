"""Record deterministic reference traces without starting Waydroid or KDE."""
import json
from pathlib import Path
import random
from policy import Policy

randomizer = random.Random(7391)
traces = []
for _ in range(32):
    policy = Policy()
    steps = []
    now = 0
    for _ in range(20):
        now += randomizer.choice([1, 3, 15, 40, 181])
        action = randomizer.choice(['launch', 'snapshot', 'tick'])
        step = {'action': action, 'now': now}
        if action == 'launch':
            step['package'] = randomizer.choice(['com.economist.lamarr', 'com.audible.application'])
            policy.launch(step['package'], now)
        elif action == 'snapshot':
            step['rows'] = [[str(index), name, '', ''] for index, name in enumerate(randomizer.sample(
                ['waydroid.com.economist.lamarr', 'waydroid.com.audible.application', 'Waydroid', 'firefox'],
                randomizer.randrange(5)))]
            policy.snapshot(step['rows'], now)
        else:
            step['busy'] = randomizer.choice([False, False, True])
            stop, expired = policy.tick(now, step['busy'])
            step['stop'] = stop
            step['expired'] = sorted(expired)
        step['windows'] = sorted(policy.windows)
        step['pending'] = sorted(policy.pending)
        steps.append(step)
    traces.append(steps)
destination = Path(__file__).resolve().parent.parent / 'policy-cases.json'
destination.write_text(json.dumps(traces, separators=(',', ':')) + '\n')
print(f'Recorded {sum(map(len, traces))} lifecycle events to {destination.name}')
