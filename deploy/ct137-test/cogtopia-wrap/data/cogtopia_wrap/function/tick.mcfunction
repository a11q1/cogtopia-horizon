# Earth terrain bounds: X -13312..13311, Z -7680..7679.
# Keep X overshoot when wrapping. North and south are closed boundaries.
execute in minecraft:overworld as @a[x=13312,y=-2048,z=-30000000,dx=29986688,dy=4096,dz=60000000] at @s run tp @s ~-26624 ~ ~
execute in minecraft:overworld as @a[x=-30000000,y=-2048,z=-30000000,dx=29986687,dy=4096,dz=60000000] at @s run tp @s ~26624 ~ ~
execute in minecraft:overworld as @a[x=-30000000,y=-2048,z=7680,dx=60000000,dy=4096,dz=29992320] at @s run tp @s ~ ~ 7679
execute in minecraft:overworld as @a[x=-30000000,y=-2048,z=-30000000,dx=60000000,dy=4096,dz=29992319] at @s run tp @s ~ ~ -7680

