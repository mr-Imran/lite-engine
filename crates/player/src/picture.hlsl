// Draws a picture into a part of a window. Everything about it is worked out beforehand (brush.rs),
// so there is as little to do for every pixel as possible.

cbuffer Numbers : register(b0)
{
    // Places in the textures: xy for the first one, zw for the second one.
    float4 start;   // what comes to the corner at the top left,
    float4 across;  // how far it is from there to the right end,
    float4 down;    // and to the bottom
    // Red, green and blue out of the three values of a pixel, and what is added.
    float4 mix[4];
};

Texture2DArray<float4> first : register(t0);
Texture2DArray<float2> second : register(t1);
SamplerState soft : register(s0);

struct Point
{
    float4 place : SV_Position;
    noperspective float4 at : AT;
};

// One triangle that is larger than the window needs no buffer and has no seam.
Point corner(uint number : SV_VertexID)
{
    float2 part = float2((number << 1) & 2, number & 2);
    Point result;
    result.place = float4(part.x * 2 - 1, 1 - part.y * 2, 0, 1);
    result.at = start + part.x * across + part.y * down;
    return result;
}

// Brightness in one texture, colours in another.
float4 video(Point from) : SV_Target
{
    float bright = first.Sample(soft, float3(from.at.xy, 0)).r;
    float2 colours = second.Sample(soft, float3(from.at.zw, 0));
    return float4(bright * mix[0].rgb + (colours.x * mix[1].rgb + (colours.y * mix[2].rgb + mix[3].rgb)), 1);
}

float4 still(Point from) : SV_Target
{
    float3 value = first.Sample(soft, float3(from.at.xy, 0)).rgb;
    return float4(value.r * mix[0].rgb + (value.g * mix[1].rgb + (value.b * mix[2].rgb + mix[3].rgb)), 1);
}
